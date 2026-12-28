//! What a meeting writes down of a recording: the words of whoever consented, each under their name at its time from
//! the start of the recording, who may read, search, download and delete them, and that they go when their time is up
//! or someone withdraws.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event;
use laravel::queue;
use laravel::storage::{self, FakeDisk};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use laravel_rust_meetings::{
    Attendee, ConsentKind, ForgetMember, GuestId, MeetingAbility, MeetingAccount, PruneTranscripts, RecordingStarted,
    RecordingUnavailable, Records, StoreRecordings, SweepRecordings, TranscribeTrack, TranscriptAccessed,
    TranscriptDeleted, TranscriptId, TranscriptLinesDeleted, TranscriptPartFailed, TranscriptReady, all_transcripts,
    give_consent, meeting, read_transcript, remove, search_transcripts, start_recording, stop_recording,
    transcript_text, transcripts_of, withdraw_consent,
};
use serde_json::json;

use crate::common::{assert_invalid, searches_what_the_test_wrote};
use crate::kept::{damage, fake_mixer, files};
use crate::scene::{Scene, attending};
use crate::web::{Heard, INBOX, STORE, User, fake_disks, hears, in_room, report, send, transcribed};

/// A recording of sound and transcript Ada made while she, Grace and Alan were in the room: Ada consented to both,
/// Grace to the transcript alone, Alan to nothing. It is stopped and its tracks are kept; Grace's track started ten
/// seconds after Ada's. Lin, invited too, never came.
pub struct Written {
    pub scene: Scene,
    pub lin: User,
    pub transcript: TranscriptId,
    ada: String,
    grace: String,
    mixer: laravel::process::ProcessFake,
    _disks: Option<(FakeDisk, FakeDisk)>,
}

impl Written {
    pub async fn new(app: &Application, ada: Heard, grace: Heard) -> laravel::Result<Self> {
        Self::recording(app, Records::SoundAndTranscript, ada, grace).await
    }

    async fn recording(app: &Application, records: Records, ada: Heard, grace: Heard) -> laravel::Result<Self> {
        let disks = fake_disks();
        Ok(Self {
            _disks: Some(disks),
            ..Self::on_faked_disks(app, records, ada, grace).await?
        })
    }

    /// The same, on disks the test faked already: for one that records again and again.
    pub async fn on_faked_disks(
        app: &Application,
        records: Records,
        ada: Heard,
        grace: Heard,
    ) -> laravel::Result<Self> {
        let mixer = fake_mixer();
        let scene = Scene::new().await?;
        let lin = User::using("Lin").await?;
        laravel_rust_meetings::invite(scene.id, &scene.ada, &[lin.member()]).await?;
        let room = scene.room.clone();
        for user in [&scene.ada, &scene.grace, &scene.alan] {
            report(app, &format!("joined {room} p:{}", user.id))
                .await
                .assert_no_content();
        }
        let (ada_is, grace_is, alan_is) = (attending(&scene.ada), attending(&scene.grace), attending(&scene.alan));
        scene.microphone(ada_is, "ada");
        scene.microphone(grace_is, "grace");
        scene.microphone(alan_is, "alan");
        give_consent(scene.id, ada_is, ConsentKind::Recording).await?;
        give_consent(scene.id, ada_is, ConsentKind::Transcript).await?;
        give_consent(scene.id, grace_is, ConsentKind::Transcript).await?;
        withdraw_consent(scene.id, alan_is, ConsentKind::Recording).await?;
        withdraw_consent(scene.id, alan_is, ConsentKind::Transcript).await?;
        start_recording(scene.id, &scene.ada, records).await?;
        scene.sync(app).await;
        let sounds = [format!("{room}: ada;"), format!("{room}: grace;")];
        let written = in_room(&room, |room| room.files.clone());
        for ((file, sound), heard) in written.iter().zip(&sounds).zip([&ada, &grace]) {
            let content = if matches!(heard, Heard::Empty) {
                ""
            } else {
                sound.as_str()
            };
            storage::disk(INBOX)?.put(file, content.to_owned()).await?;
        }
        let [ada_sound, grace_sound] = sounds;
        hears(&ada_sound, ada);
        hears(&grace_sound, grace);
        stop_recording(scene.id, &scene.ada).await?;
        scene.sync(app).await;
        let transcript: Option<i64> = db::table("meeting_transcripts").value("id").await?;
        let transcript = TranscriptId::new(transcript.unwrap_or_default());
        let started: Option<Timestamp> = db::table("meeting_transcripts").value("started_at").await?;
        if let Some(started) = started {
            for (file, after) in written.iter().zip([0, 10]) {
                db::table("meeting_recording_tracks")
                    .filter(col("file").eq(file.as_str()))
                    .update(laravel::db::values! { started_at: started + after.seconds() })
                    .await?;
            }
        }
        app.job(StoreRecordings::of(scene.id)).await.assert_succeeded();
        Ok(Self {
            scene,
            lin,
            transcript,
            ada: ada_sound,
            grace: grace_sound,
            mixer,
            _disks: None,
        })
    }

    /// Runs the job of each kept track that waits to be written down, one after the other as the worker would.
    pub async fn transcribes(&self, app: &Application) -> Runs {
        let waiting: Vec<i64> = db::table("meeting_recording_tracks")
            .filter(col("state").eq("stored"))
            .filter(col("transcript_state").eq("pending"))
            .order_by(col("id").asc())
            .pluck("id")
            .await
            .unwrap_or_default();
        let mut runs = Vec::new();
        for track in waiting {
            runs.push(app.job(TranscribeTrack::of(track)).await);
        }
        Runs(runs)
    }

    fn text_path(&self) -> String {
        format!("/meetings/{}/transcripts/{}/text", self.scene.id, self.transcript.get())
    }

    fn path(&self) -> String {
        format!("/meetings/{}/transcripts/{}", self.scene.id, self.transcript.get())
    }
}

/// What the job of each track that waited did, in the order of the tracks.
pub struct Runs(pub Vec<laravel::testing::TestJobResult>);

impl Runs {
    #[track_caller]
    pub fn assert_succeeded(&self) {
        for run in &self.0 {
            run.assert_succeeded();
        }
    }
}

/// The lines of every transcript in the order they were said: when, who, what.
async fn lines() -> laravel::Result<Vec<(i64, String, String)>> {
    #[derive(laravel::db::FromRow)]
    struct Line {
        start_ms: i64,
        name: String,
        text: String,
    }
    let lines: Vec<Line> = db::table("meeting_transcript_lines")
        .select([
            "meeting_transcript_lines.start_ms",
            "meeting_transcript_speakers.name",
            "meeting_transcript_lines.text",
        ])
        .join(
            "meeting_transcript_speakers",
            col("meeting_transcript_speakers.id").eq(col("meeting_transcript_lines.speaker_id")),
        )
        .order_by(col("meeting_transcript_lines.start_ms").asc())
        .get()
        .await?;
    Ok(lines
        .into_iter()
        .map(|line| (line.start_ms, line.name, line.text))
        .collect())
}

fn said(lines: &[(i64, &str, &str)]) -> Vec<(i64, String, String)> {
    lines
        .iter()
        .map(|(at, name, text)| (*at, (*name).to_owned(), (*text).to_owned()))
        .collect()
}

/// Where the transcript of each track stands, oldest first, and whether its sound is kept to listen to.
async fn tracks() -> laravel::Result<Vec<(Option<String>, bool)>> {
    #[derive(laravel::db::FromRow)]
    struct Track {
        transcript_state: Option<String>,
        keeps_sound: bool,
    }
    let tracks: Vec<Track> = db::table("meeting_recording_tracks")
        .select(["transcript_state", "keeps_sound"])
        .order_by("id")
        .get()
        .await?;
    Ok(tracks
        .into_iter()
        .map(|track| (track.transcript_state, track.keeps_sound))
        .collect())
}

fn track(state: &str, keeps_sound: bool) -> (Option<String>, bool) {
    (Some(state.to_owned()), keeps_sound)
}

/// Whether the transcript is ready: no part of it waits to be written down any more.
async fn is_ready() -> laravel::Result<bool> {
    db::table("meeting_transcripts")
        .filter(col("ready_at").is_not_null())
        .exists()
        .await
}

async fn missing_parts() -> laravel::Result<Vec<i32>> {
    db::table("meeting_transcripts").pluck("missing_parts").await
}

/// The file the media server writes Grace's track into, which she recorded for the transcript alone.
async fn grace_file(column: &str) -> laravel::Result<String> {
    let file: Option<String> = db::table("meeting_recording_tracks")
        .filter(col("keeps_sound").eq(false))
        .value(column)
        .await?;
    Ok(file.unwrap_or_default())
}

pub const ADA_SAYS: [(u64, u64, &str); 2] = [(1000, 2000, "Hallo zusammen"), (13_000, 14_000, "Dann fangen wir an")];
pub const GRACE_SAYS: [(u64, u64, &str); 1] = [(2000, 2500, "Guten Morgen")];

#[laravel::test(app = crate::web::create_app)]
async fn the_lines_of_everyone_who_consented_read_as_one_conversation(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;

    written.transcribes(&app).await.assert_succeeded();

    // Grace's track started ten seconds later: her line comes between Ada's two.
    assert_eq!(
        lines().await?,
        said(&[
            (1000, "Ada", "Hallo zusammen"),
            (12_000, "Grace", "Guten Morgen"),
            (13_000, "Ada", "Dann fangen wir an"),
        ])
    );
    let ready: Option<Timestamp> = db::table("meeting_transcripts").value("ready_at").await?;
    assert!(ready.is_some());
    // Lin takes part, but never came into the room.
    let Scene { ada, grace, alan, .. } = &written.scene;
    events.assert_dispatched_where::<TranscriptReady>(|ready| {
        ready.transcript_id == written.transcript
            && ready.title.as_deref() == Some("Review")
            && ready.missing_parts == 0
            && ready.recipients == [ada.member(), grace.member(), alan.member()]
    });
    events.assert_dispatched_where::<RecordingStarted>(|started| started.records == Records::SoundAndTranscript);
    // Grace's sound was recorded for the transcript alone: it is in no mix and goes once written down.
    assert_eq!(tracks().await?, [track("done", true), track("done", false)]);
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    assert_eq!(tracks().await?, [track("done", true)]);
    written
        .mixer
        .assert_ran_where(|ran| ran.command().contains("amix=inputs=1"));
    assert!(
        written
            .mixer
            .ran()
            .iter()
            .all(|ran| !ran.command().contains("amix=inputs=2"))
    );
    assert_eq!(files(INBOX).await?, Vec::<String>::new());
    assert_eq!(files(STORE).await?.len(), 2, "Ada's track and the mix");
    Ok(())
}

/// The room asks once the recording started: Ada consents to the sound, then to the transcript. Her track of the sound
/// alone is stopped for one of both, and the media server reports the stopped one as broken off while the stop is still
/// on its way, as LiveKit does for a track stopped before it ran: that is no failure. The room never shows the
/// recording as interrupted, and her track of both starts at once, not after the pause a failure earns.
#[laravel::test(app = crate::web::create_app)]
async fn consenting_to_the_transcript_after_the_sound_records_both_at_once(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    give_consent(scene.id, ada, ConsentKind::Recording).await?;
    scene.sync(&app).await;
    assert_eq!(tracks().await?, [(None, true)]);
    let sound = in_room(&scene.room, |room| room.captures[0].clone());

    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    let aborted = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
    report(&app, &aborted).await.assert_no_content();
    scene.sync(&app).await;

    assert_eq!(tracks().await?, [(None, true), track("pending", true)]);
    let recorded: Vec<String> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("state")
        .await?;
    assert_eq!(recorded, ["empty", "recording"]);
    assert!(!scene.interrupted());
    broadcasts.assert_not_broadcasted::<RecordingUnavailable>();
    Ok(())
}

/// Ada consents to the transcript, and after `ran` to the sound: her track of the words alone is stopped for one of
/// both, and the media server reports it broken off. How many parts the transcript misses then.
async fn words_replaced_after(app: &Application, ran: laravel::time::Span) -> laravel::Result<i32> {
    app.freeze_time();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    scene.sync(app).await;
    assert_eq!(tracks().await?, [track("pending", false)]);
    let words = in_room(&scene.room, |room| room.captures[0].clone());
    app.travel(ran);

    give_consent(scene.id, ada, ConsentKind::Recording).await?;
    scene.sync(app).await;
    let aborted = format!("broken {} {} {}", scene.room, words.id.as_str(), words.track.as_str());
    report(app, &aborted).await.assert_no_content();

    assert_eq!(tracks().await?, [track("failed", false), track("pending", true)]);
    Ok(db::table("meeting_transcripts")
        .value("missing_parts")
        .await?
        .unwrap_or_default())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_track_replaced_by_the_sound_doesnt_keep_its_transcript_waiting(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();

    assert_eq!(words_replaced_after(&app, 3.seconds()).await?, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_track_replaced_at_once_misses_no_part(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();

    assert_eq!(words_replaced_after(&app, 200.milliseconds()).await?, 0);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_track_replaced_at_once_misses_no_part_when_the_report_overtakes_its_stop(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    scene.sync(&app).await;
    let words = in_room(&scene.room, |room| room.captures.remove(0));
    app.travel(200.milliseconds());
    give_consent(scene.id, ada, ConsentKind::Recording).await?;

    let aborted = format!("broken {} {} {}", scene.room, words.id.as_str(), words.track.as_str());
    report(&app, &aborted).await.assert_no_content();
    scene.sync(&app).await;

    assert_eq!(tracks().await?, [track("failed", false), track("pending", true)]);
    let missing: Option<i32> = db::table("meeting_transcripts").value("missing_parts").await?;
    assert_eq!(missing, Some(0));
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_given_up_for_its_lost_answer_and_recorded_after_all_is_written_down(
    app: Application,
) -> laravel::Result<()> {
    let _disks = fake_disks();
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    start_recording(scene.id, &scene.ada, Records::Transcript).await?;
    scene.sync(&app).await;
    // The media server took the track on, but its answer got lost: it lists it no more until it reports its end.
    let capture = in_room(&scene.room, |room| room.captures.remove(0));
    db::table("meeting_recording_tracks")
        .update(values! { state: "starting", capture_id: None::<String> })
        .await?;
    stop_recording(scene.id, &scene.ada).await?;
    app.travel(3.minutes());
    scene.sync(&app).await;
    assert_eq!(tracks().await?, [track("failed", false)]);

    let over = format!("over {} {} {}", scene.room, capture.id.as_str(), capture.track.as_str());
    let stores = queue.pushed::<StoreRecordings>().len();
    report(&app, &over).await.assert_no_content();

    queue.assert_pushed_times::<StoreRecordings>(stores + 1);
    assert_eq!(tracks().await?, [track("pending", false)]);
    let shown = laravel_rust_meetings::transcripts_of(scene.id, &scene.ada).await?;
    assert_eq!((shown[0].waiting_parts, shown[0].missing_parts), (1, 0));
    let file = in_room(&scene.room, |room| room.files[0].clone());
    let sound = format!("{}: ada;", scene.room);
    storage::disk(INBOX)?.put(&file, sound.clone()).await?;
    hears(&sound, Heard::Says(ADA_SAYS.to_vec()));
    app.job(StoreRecordings::of(scene.id)).await.assert_succeeded();
    let waiting: i64 = db::table("meeting_recording_tracks")
        .value("id")
        .await?
        .unwrap_or_default();
    app.job(TranscribeTrack::of(waiting)).await.assert_succeeded();

    assert_eq!(lines().await?.len(), 2);
    let ready = laravel_rust_meetings::transcripts_of(scene.id, &scene.ada).await?;
    assert_eq!((ready[0].waiting_parts, ready[0].missing_parts), (0, 0));
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn alan_who_consented_to_nothing_is_neither_recorded_nor_written_down(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;

    assert_eq!(written.scene.recorded(), Vec::<String>::new());
    let tracks: u64 = db::table("meeting_recording_tracks").count().await?;
    assert_eq!(tracks, 2);
    written.transcribes(&app).await.assert_succeeded();
    let names: Vec<String> = db::table("meeting_transcript_speakers")
        .order_by("id")
        .pluck("name")
        .await?;
    assert_eq!(names, ["Ada", "Grace"]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn only_what_the_host_asked_for_is_recorded(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();

    // The sound alone: Grace, who consented to the transcript alone, isn't recorded, and there is no transcript.
    let sound = Written::recording(&app, Records::Sound, Heard::Busy, Heard::Busy).await?;
    assert_eq!(tracks().await?, [(None, true)]);
    let transcripts: u64 = db::table("meeting_transcripts").count().await?;
    assert_eq!(transcripts, 0);
    let notice = in_room(&sound.scene.room, |room| room.notice.clone());
    assert!(notice.recording.is_none());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_alone_keeps_no_sound_of_anyone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::recording(
        &app,
        Records::Transcript,
        Heard::Says(ADA_SAYS.to_vec()),
        Heard::Says(GRACE_SAYS.to_vec()),
    )
    .await?;
    assert_eq!(tracks().await?, [track("pending", false), track("pending", false)]);

    written.transcribes(&app).await.assert_succeeded();
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();

    assert_eq!(tracks().await?, []);
    assert_eq!(lines().await?.len(), 3);
    assert_eq!(files(STORE).await?, Vec::<String>::new());
    let kept = laravel_rust_meetings::recordings_of(written.scene.id, &written.scene.ada).await?;
    assert_eq!(kept[0].recorded, Vec::<laravel_rust_meetings::Attendee>::new());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_room_shows_whose_words_are_written_down(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let room = scene.room.clone();
    for user in [&scene.ada, &scene.grace] {
        report(&app, &format!("joined {room} p:{}", user.id))
            .await
            .assert_no_content();
    }
    let (ada, grace) = (attending(&scene.ada), attending(&scene.grace));
    scene.microphone(ada, "ada");
    scene.microphone(grace, "grace");
    give_consent(scene.id, ada, ConsentKind::Recording).await?;
    give_consent(scene.id, grace, ConsentKind::Transcript).await?;

    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    scene.sync(&app).await;

    let notice = in_room(&room, |room| room.notice.recording.clone()).unwrap();
    assert_eq!(notice.records, Records::SoundAndTranscript);
    assert_eq!(notice.attendees, [ada]);
    assert_eq!(notice.transcribed, [grace]);

    // Ada consents to the transcript too: her track is stopped, and a new one records both from now on.
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    scene.sync(&app).await;
    let notice = in_room(&room, |room| room.notice.recording.clone()).unwrap();
    assert_eq!(notice.attendees, [ada]);
    assert_eq!(notice.transcribed, [grace, ada]);
    let consents: Vec<Option<i64>> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("transcript_consent_id")
        .await?;
    assert_eq!(consents.len(), 3);
    assert!(consents[0].is_none() && consents[1].is_some() && consents[2].is_some());
    Ok(())
}

#[laravel::test(app = crate::web::create_app_that_cant_transcribe)]
async fn without_a_transcriber_no_recording_asks_for_a_transcript(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let path = format!("/meetings/{}/recording", scene.id);

    let refused = send(
        &app,
        "POST",
        &path,
        Some(&scene.ada),
        Some(json!({ "records": "transcript" })),
    )
    .await;
    refused.assert_status(StatusCode::CONFLICT);
    assert_eq!(refused.json()["message"], "Transcripts aren't possible right now.");
    let recordings: u64 = db::table("meeting_recordings").count().await?;
    assert_eq!(recordings, 0);
    send(
        &app,
        "POST",
        &path,
        Some(&scene.ada),
        Some(json!({ "records": "sound" })),
    )
    .await
    .assert_ok();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_route_asks_the_host_before_it_reads_what_to_record(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let path = format!("/meetings/{}/recording", scene.id);
    let other = User::recorder("Ruth").await?;

    send(&app, "POST", &path, None, Some(json!({ "records": "sound" })))
        .await
        .assert_unauthorized();
    send(
        &app,
        "POST",
        &path,
        Some(&other),
        Some(json!({ "records": "nonsense" })),
    )
    .await
    .assert_not_found();
    let invalid = send(
        &app,
        "POST",
        &path,
        Some(&scene.ada),
        Some(json!({ "records": "nonsense" })),
    )
    .await;
    invalid.assert_unprocessable();
    assert_eq!(
        invalid.json()["errors"]["records"][0],
        "Choose sound, transcript or both."
    );

    let started = send(
        &app,
        "POST",
        &path,
        Some(&scene.ada),
        Some(json!({ "records": "sound_and_transcript" })),
    )
    .await;
    started.assert_ok();
    assert_eq!(started.json()["records"], "sound_and_transcript");
    let asks: Vec<bool> = db::table("meeting_recordings").pluck("asks_transcript").await?;
    assert_eq!(asks, [true]);
    let transcripts: u64 = db::table("meeting_transcripts").count().await?;
    assert_eq!(transcripts, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_busy_transcriber_is_asked_again_later_without_a_failure(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Busy, Heard::Busy).await?;

    let runs = written.transcribes(&app).await;

    assert_eq!(runs.0.len(), 2);
    for run in &runs.0 {
        run.assert_released_after(60.seconds());
    }

    assert_eq!(lines().await?, []);
    assert_eq!(tracks().await?, [track("pending", true), track("pending", false)]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn sound_that_cant_be_read_leaves_a_part_missing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Unreadable).await?;

    written.transcribes(&app).await.assert_succeeded();

    assert_eq!(lines().await?.len(), 2);
    assert_eq!(tracks().await?, [track("done", true), track("failed", false)]);
    let missing: Vec<i32> = db::table("meeting_transcripts").pluck("missing_parts").await?;
    assert_eq!(missing, [1]);
    events.assert_dispatched_where::<TranscriptPartFailed>(|failed| failed.attendee == attending(&written.scene.grace));
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 1);
    let shown = laravel_rust_meetings::transcripts_of(written.scene.id, &written.scene.ada).await?;
    assert_eq!(shown[0].missing_parts, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn an_empty_track_is_missing_from_the_transcript_without_a_run(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Empty).await?;

    app.travel(2.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    written.transcribes(&app).await.assert_succeeded();

    assert_eq!(lines().await?.len(), 2);
    assert_eq!(tracks().await?, [track("done", true), track("failed", false)]);
    let missing: Vec<i32> = db::table("meeting_transcripts").pluck("missing_parts").await?;
    assert_eq!(missing, [1]);
    events.assert_dispatched_where::<TranscriptPartFailed>(|failed| failed.attendee == attending(&written.scene.grace));
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 1);
    // The empty file starts no run again: it went with her lost track, and the sweep finds nothing to do.
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    let stores = queue.pushed::<StoreRecordings>().len();
    app.travel(10.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    assert_eq!(queue.pushed::<StoreRecordings>().len(), stores);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_run_that_broke_off_goes_on_where_it_was_without_a_line_twice(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let long: Vec<(u64, u64, &'static str)> = (0..25)
        .map(|second| (second * 1000, second * 1000 + 900, "und weiter"))
        .collect();
    let written = Written::new(
        &app,
        Heard::BreaksAfter(22, long.clone()),
        Heard::Says(GRACE_SAYS.to_vec()),
    )
    .await?;

    let runs = written.transcribes(&app).await;
    runs.0[0].assert_failed();
    // Grace's track doesn't wait for Ada's.
    runs.0[1].assert_succeeded();

    // Ada's first block of twenty is kept, the two after it aren't.
    let said = lines().await?;
    assert_eq!(said.iter().filter(|line| line.1 == "Ada").count(), 20);
    assert_eq!(said.iter().filter(|line| line.1 == "Grace").count(), 1);
    let until: Vec<i64> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("transcribed_until_ms")
        .await?;
    assert_eq!(until[0], 19_900);

    hears(&written.ada, Heard::Says(long));
    written.transcribes(&app).await.assert_succeeded();

    assert_eq!(transcribed(&written.ada), [0, 19_900]);
    let ada: Vec<(i64, String, String)> = lines().await?.into_iter().filter(|line| line.1 == "Ada").collect();
    assert_eq!(ada.len(), 25);
    let starts: Vec<i64> = ada.iter().map(|line| line.0).collect();
    assert_eq!(starts, (0..25).map(|second| second * 1000).collect::<Vec<_>>());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_that_used_up_its_tries_is_given_up_alone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let events = event::fake();
    let queue = queue::fake();
    let written = Written::new(&app, Heard::BreaksAfter(0, ADA_SAYS.to_vec()), Heard::Busy).await?;
    let ada: i64 = db::table("meeting_recording_tracks")
        .order_by("id")
        .value("id")
        .await?
        .unwrap_or_default();
    drop(queue);

    // Without the fake the job runs at once, on no queue but this one: its error is its last, and `failed` follows.
    let _failed = TranscribeTrack::of(ada).dispatch().await.unwrap_err();

    assert_eq!(tracks().await?, [track("failed", true), track("pending", false)]);
    let missing: Vec<i32> = db::table("meeting_transcripts").pluck("missing_parts").await?;
    assert_eq!(missing, [1]);
    events.assert_dispatched_where::<TranscriptPartFailed>(|failed| failed.attendee == attending(&written.scene.ada));
    events.assert_not_dispatched::<TranscriptReady>();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_deleted_while_it_is_written_down_leaves_no_track_waiting(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let said: Vec<(u64, u64, &'static str)> = (0..30)
        .map(|second| (second * 1000, second * 1000 + 500, "ja"))
        .collect();
    hears(
        &written.ada,
        Heard::DeletedAfter {
            after: 25,
            said,
            meeting: written.scene.id,
            transcript: written.transcript,
            host: written.scene.ada.clone(),
        },
    );
    let sealed: Vec<String> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("sealed_file")
        .await?;
    let stores = queue.pushed::<StoreRecordings>().len();

    written.transcribes(&app).await.assert_succeeded();

    // Neither Ada's run nor Grace's track, which waited for the transcriber, waits for the deleted transcript.
    assert_eq!(lines().await?, []);
    assert_eq!(tracks().await?, [track("done", true), track("done", false)]);
    let since: Vec<Option<Timestamp>> = db::table("meeting_recording_tracks")
        .pluck("transcribing_since")
        .await?;
    assert_eq!(since, [None, None]);
    // The sound recorded for the transcript alone goes now, not when the sweep comes by hours later.
    assert_eq!(queue.pushed::<StoreRecordings>().len(), stores + 1);
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    let kept = files(STORE).await?;
    assert!(kept.contains(&sealed[0]), "{kept:?}");
    assert!(!kept.contains(&sealed[1]), "{kept:?}");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_consent_withdrawn_while_it_is_written_down_ends_the_run_without_a_line(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let scene_grace = |written: &Written| attending(&written.scene.grace);
    let mut written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let grace = scene_grace(&written);
    let said: Vec<(u64, u64, &'static str)> = (0..30)
        .map(|second| (second * 1000, second * 1000 + 500, "ja"))
        .collect();
    hears(
        &written.grace,
        Heard::WithdrawnAfter {
            after: 25,
            said,
            meeting: written.scene.id,
            attendee: grace,
        },
    );
    written.lin = User::using("Lin2").await?;

    written.transcribes(&app).await.assert_succeeded();

    // Twenty were kept before she withdrew, and the withdrawal deleted them; none came after.
    let names: Vec<String> = lines().await?.into_iter().map(|line| line.1).collect();
    assert_eq!(names, ["Ada", "Ada"]);
    assert_eq!(tracks().await?, [track("done", true), track("withdrawn", false)]);
    // Hers was the last part it waited for: it is ready, and misses nothing she didn't take back.
    assert!(is_ready().await?);
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 0);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn withdrawing_the_last_track_that_waits_makes_the_transcript_ready(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let _ = written.transcribes(&app).await;
    assert_eq!(tracks().await?, [track("done", true), track("pending", false)]);
    assert!(!is_ready().await?);

    withdraw_consent(
        written.scene.id,
        attending(&written.scene.grace),
        ConsentKind::Transcript,
    )
    .await?;

    assert!(is_ready().await?);
    events.assert_dispatched_where::<TranscriptReady>(|ready| {
        ready.transcript_id == written.transcript && ready.missing_parts == 0
    });
    let shown = laravel_rust_meetings::transcripts_of(written.scene.id, &written.scene.ada).await?;
    assert_eq!((shown[0].waiting_parts, shown[0].missing_parts), (0, 0));
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_was_taken_out_of_the_meeting_hears_nothing_of_its_transcript(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    let Scene {
        id, ada, grace, alan, ..
    } = &written.scene;
    laravel_rust_meetings::remove(*id, ada, alan.member()).await?;

    written.transcribes(&app).await.assert_succeeded();

    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.recipients == [ada.member(), grace.member()]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_deleted_account_whose_track_waits_leaves_the_transcript_ready(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let _ = written.transcribes(&app).await;

    app.job(ForgetMember::new(written.scene.grace.member()))
        .await
        .assert_succeeded();

    assert_eq!(tracks().await?, [track("done", true), track("withdrawn", false)]);
    assert!(is_ready().await?);
    events.assert_dispatched::<TranscriptReady>();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn deleting_the_recording_while_a_track_waits_leaves_the_transcript_ready_without_it(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let _ = written.transcribes(&app).await;
    let recording: Option<i64> = db::table("meeting_recordings").value("id").await?;
    let recording = laravel_rust_meetings::RecordingId::new(recording.unwrap_or_default());

    laravel_rust_meetings::delete_recording(written.scene.id, recording, &written.scene.ada).await?;

    // The transcript stays with Ada's lines; Grace's sound went before it was written down.
    assert_eq!(lines().await?.len(), 2);
    assert!(is_ready().await?);
    assert_eq!(missing_parts().await?, [1]);
    events.assert_dispatched_where::<TranscriptPartFailed>(|failed| failed.attendee == attending(&written.scene.grace));
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_whose_seal_broke_on_the_disk_is_given_up_without_another_try(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    damage(&grace_file("sealed_file").await?).await?;

    written.transcribes(&app).await.assert_succeeded();

    assert_eq!(tracks().await?, [track("done", true), track("failed", false)]);
    assert_eq!(missing_parts().await?, [1]);
    assert!(is_ready().await?);
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_lost_for_a_file_that_came_late_is_written_down_after_all(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Empty).await?;
    app.travel(2.minutes());
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    written.transcribes(&app).await.assert_succeeded();
    assert_eq!(tracks().await?, [track("done", true), track("failed", false)]);
    assert_eq!((is_ready().await?, missing_parts().await?), (true, vec![1]));
    assert_eq!(
        files(INBOX).await?,
        Vec::<String>::new(),
        "the empty file goes once the track is lost"
    );

    hears(&written.grace, Heard::Says(GRACE_SAYS.to_vec()));
    storage::disk(INBOX)?
        .put(&grace_file("file").await?, written.grace.clone())
        .await?;
    app.job(SweepRecordings::default()).await.assert_succeeded();
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();
    assert_eq!(tracks().await?, [track("done", true), track("pending", false)]);
    assert_eq!((is_ready().await?, missing_parts().await?), (false, vec![0]));
    written.transcribes(&app).await.assert_succeeded();

    assert_eq!(lines().await?.len(), 3);
    assert_eq!(tracks().await?, [track("done", true), track("done", false)]);
    assert_eq!((is_ready().await?, missing_parts().await?), (true, vec![0]));
    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.missing_parts == 0);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn withdrawing_the_transcript_deletes_the_lines_of_whoever_withdrew_alone(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();

    // Grace can't sign in any more; a host withdraws it on her request.
    laravel_rust_meetings::withdraw_consent_for(
        written.scene.id,
        attending(&written.scene.grace),
        ConsentKind::Transcript,
        &written.scene.ada,
    )
    .await?;

    let names: Vec<String> = lines().await?.into_iter().map(|line| line.1).collect();
    assert_eq!(names, ["Ada", "Ada"]);
    let speakers: Vec<String> = db::table("meeting_transcript_speakers").pluck("name").await?;
    assert_eq!(speakers, ["Ada"]);
    events.assert_dispatched_where::<TranscriptLinesDeleted>(|deleted| {
        deleted.attendee == attending(&written.scene.grace) && deleted.by == Some(written.scene.ada.member())
    });
    Ok(())
}

// An agent and a guest with Grace's key withdraw their own consent: Grace's lines stay, as their keys count apart.
#[laravel::test(app = crate::web::create_app)]
async fn withdrawing_with_the_key_of_someone_else_of_another_kind_keeps_their_lines(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let (id, grace) = (written.scene.id, written.scene.grace.id);
    let agent = Attendee::Member(Member::Agent(grace));
    laravel_rust_meetings::invite(id, &written.scene.ada, &[Member::Agent(grace)]).await?;
    let now = Timestamp::now();
    db::table("meeting_guests")
        .insert(values! {
            id: grace,
            meeting_id: id,
            name: "Gail",
            consent_at: now,
            arrived_at: now,
            admitted_at: now,
        })
        .await?;
    let guest = Attendee::Guest(GuestId::new(grace));

    for attendee in [agent, guest] {
        give_consent(id, attendee, ConsentKind::Transcript).await?;
        withdraw_consent(id, attendee, ConsentKind::Transcript).await?;
    }

    let names: Vec<String> = lines().await?.into_iter().map(|line| line.1).collect();
    assert_eq!(names, ["Ada", "Grace", "Ada"]);
    let speakers: Vec<String> = db::table("meeting_transcript_speakers")
        .order_by("id")
        .pluck("name")
        .await?;
    assert_eq!(speakers, ["Ada", "Grace"]);
    events.assert_not_dispatched::<TranscriptLinesDeleted>();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn withdrawing_the_sound_keeps_it_until_it_is_written_down_and_out_of_every_mix(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;

    withdraw_consent(written.scene.id, attending(&written.scene.ada), ConsentKind::Recording).await?;

    assert_eq!(tracks().await?, [track("pending", false), track("pending", false)]);
    let mixes: Vec<bool> = db::table("meeting_recordings").pluck("needs_mix").await?;
    assert_eq!(mixes, [true]);
    written.transcribes(&app).await.assert_succeeded();
    app.job(StoreRecordings::of(written.scene.id)).await.assert_succeeded();

    assert_eq!(lines().await?.len(), 3);
    assert_eq!(tracks().await?, []);
    assert_eq!(files(STORE).await?, Vec::<String>::new());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_was_in_the_room_reads_and_downloads_and_nobody_else(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;
    let stranger = User::recorder("Sam").await?;
    // Alan was in the room too, and left; Lin never came, Sam has no part in the meeting.
    report(
        &app,
        &format!("left {} p:{}", written.scene.room, written.scene.alan.id),
    )
    .await
    .assert_no_content();

    let text = app.get(written.text_path()).acting_as(&written.scene.grace).await;
    text.assert_ok()
        .assert_header("content-type", "text/plain; charset=utf-8")
        .assert_header("cache-control", "private, no-store");
    assert_eq!(
        text.header("content-disposition"),
        Some(format!("attachment; filename=\"transcript-{}.txt\"", written.transcript.get()).as_str())
    );
    assert_eq!(
        text.text(),
        "Review\n\n[00:00:01] Ada: Hallo zusammen\n[00:00:12] Grace: Guten Morgen\n[00:00:13] Ada: Dann fangen wir an\n"
    );
    events.assert_dispatched_where::<TranscriptAccessed>(|accessed| {
        accessed.downloaded && accessed.by == written.scene.grace.member()
    });
    app.get(written.text_path())
        .acting_as(&written.scene.alan)
        .await
        .assert_ok();
    app.get(written.text_path()).acting_as(&manager).await.assert_ok();
    app.get(written.text_path())
        .acting_as(&written.lin)
        .await
        .assert_not_found();
    app.get(written.text_path())
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(written.text_path()).await.assert_unauthorized();
    let other = format!(
        "/meetings/{}/transcripts/{}/text",
        written.scene.id,
        written.transcript.get() + 1
    );
    app.get(other).acting_as(&written.scene.ada).await.assert_not_found();

    let found = app
        .get(format!("{}?q=Morgen", written.path()))
        .acting_as(&written.scene.grace)
        .await;
    found.assert_ok();
    if searches_what_the_test_wrote() {
        assert_eq!(found.json().as_array().unwrap().len(), 1);
        assert_eq!(found.json()[0]["text"], "Guten Morgen");
    }
    let all = app.get(written.path()).acting_as(&written.scene.alan).await;
    assert_eq!(all.json().as_array().unwrap().len(), 3);
    events.assert_dispatched_where::<TranscriptAccessed>(|accessed| {
        !accessed.downloaded && accessed.by == written.scene.alan.member()
    });
    Ok(())
}

/// An AI agent with the key `key`, as an application may have one beside a person with the same key.
struct Agent(i64);

impl MeetingAccount for Agent {
    fn member(&self) -> Member {
        Member::Agent(self.0)
    }

    fn display_name(&self) -> String {
        "Agent".to_owned()
    }

    fn may(&self, ability: MeetingAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(ability == MeetingAbility::Use))
    }
}

// People and agents count their keys apart: an agent with Grace's key, never in the room, reads nothing of it.
#[laravel::test(app = crate::web::create_app)]
async fn an_agent_with_the_key_of_someone_in_the_room_reads_nothing_of_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let (id, grace) = (written.scene.id, &written.scene.grace);
    let agent = Agent(grace.id);
    laravel_rust_meetings::invite(id, &written.scene.ada, &[agent.member()]).await?;

    assert_eq!(transcripts_of(id, &agent).await?.len(), 0);
    assert_eq!(all_transcripts(&agent, None).await?.len(), 0);
    let read = read_transcript(id, written.transcript, &agent, None).await.unwrap_err();
    assert_eq!(read.status(), StatusCode::NOT_FOUND);
    let downloaded = transcript_text(id, written.transcript, &agent).await.unwrap_err();
    assert_eq!(downloaded.status(), StatusCode::NOT_FOUND);
    assert_eq!(search_transcripts(&agent, "Morgen", None).await?.len(), 0);
    assert_eq!(transcripts_of(id, grace).await?.len(), 1);
    assert_eq!(all_transcripts(grace, None).await?.len(), 1);
    assert_eq!(read_transcript(id, written.transcript, grace, None).await?.len(), 3);
    if searches_what_the_test_wrote() {
        assert_eq!(search_transcripts(grace, "Morgen", None).await?.len(), 1);
    }
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn an_agent_with_the_key_of_someone_in_the_room_hears_no_recording(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    let (id, grace) = (written.scene.id, &written.scene.grace);
    let agent = Agent(grace.id);
    laravel_rust_meetings::invite(id, &written.scene.ada, &[agent.member()]).await?;

    assert_eq!(laravel_rust_meetings::recordings_of(id, &agent).await?.len(), 0);
    assert_eq!(laravel_rust_meetings::recordings_of(id, grace).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_guest_with_the_key_of_a_person_speaks_under_their_own_name(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    let (id, ada) = (written.scene.id, written.scene.ada.id);
    let now = Timestamp::now();
    db::table("meeting_guests")
        .insert(values! { id: ada, meeting_id: id, name: "Gail", consent_at: now, arrived_at: now, admitted_at: now })
        .await?;
    let consent = db::table("meeting_consents")
        .insert_get_id(
            values! { meeting_id: id, attendee_kind: "guest", attendee_id: ada, kind: "transcript", given_at: now },
            "id",
        )
        .await?;
    let grace_consent = db::table("meeting_consents")
        .filter(col("attendee_kind").eq("person"))
        .filter(col("attendee_id").eq(written.scene.grace.id))
        .filter(col("kind").eq("transcript"))
        .value::<i64>("id");
    db::table("meeting_recording_tracks")
        .filter(col("transcript_consent_id").eq(grace_consent.await?.unwrap_or_default()))
        .update(values! { transcript_consent_id: consent })
        .await?;
    let tracks: Vec<i64> = db::table("meeting_recording_tracks")
        .order_by(col("id").desc())
        .pluck("id")
        .await?;

    // The guest first: Ada's lines then look for her among two speakers with her key.
    for track in tracks {
        app.job(TranscribeTrack::of(track)).await.assert_succeeded();
    }

    let names: Vec<String> = lines().await?.into_iter().map(|line| line.1).collect();
    assert_eq!(names, ["Ada", "Gail", "Ada"]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn an_agent_with_the_key_of_someone_who_consented_may_not_withdraw_in_their_meeting(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let id = written.scene.id;
    let agent = Attendee::Member(Member::Agent(written.scene.grace.id));

    let refused = withdraw_consent(id, agent, ConsentKind::Transcript).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    let agents: u64 = db::table("meeting_consents")
        .filter(col("attendee_kind").eq("agent"))
        .count()
        .await?;
    assert_eq!(agents, 0);
    assert_eq!(lines().await?.len(), 3);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_list_of_a_meeting_says_where_each_transcript_stands(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Busy).await?;
    let path = format!("/meetings/{}/transcripts", written.scene.id);

    let writing = app.get(&path).acting_as(&written.scene.grace).await;
    writing.assert_ok();
    assert_eq!(writing.json()[0]["state"], "writing");
    assert_eq!(writing.json()[0]["waiting_parts"], 2);
    assert_eq!(writing.json()[0]["can_manage"], false);
    let runs = written.transcribes(&app).await;
    runs.0[0].assert_succeeded();
    runs.0[1].assert_released();
    hears(&written.grace, Heard::Says(GRACE_SAYS.to_vec()));
    written.transcribes(&app).await.assert_succeeded();

    let ready = app.get(&path).acting_as(&written.scene.ada).await.json();
    assert_eq!(ready[0]["state"], "ready");
    assert_eq!(ready[0]["waiting_parts"], 0);
    assert_eq!(ready[0]["can_manage"], true);
    let names: Vec<&str> = ready[0]["speakers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|speaker| speaker["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Ada", "Grace"]);
    let ended = ready[0]["ended_at"].as_str().unwrap().parse::<Timestamp>()?;
    let deleted = ready[0]["deleted_at"].as_str().unwrap().parse::<Timestamp>()?;
    assert_eq!(deleted, ended + (365 * 24).hours());
    // Lin was invited and never came: she sees the meeting, and none of what was said in it.
    let invited = app.get(&path).acting_as(&written.lin).await;
    invited.assert_ok();
    assert_eq!(invited.json(), json!([]));
    let stranger = User::using("Sam").await?;
    app.get(&path).acting_as(&stranger).await.assert_not_found();
    app.get(&path).await.assert_unauthorized();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_host_deletes_a_transcript_and_a_reader_may_not(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();

    send(&app, "DELETE", &written.path(), None, None)
        .await
        .assert_unauthorized();
    send(&app, "DELETE", &written.path(), Some(&written.lin), None)
        .await
        .assert_not_found();
    let refused = send(&app, "DELETE", &written.path(), Some(&written.scene.grace), None).await;
    refused.assert_forbidden();
    assert_eq!(refused.json()["message"], "Only a host of this meeting can do that.");
    assert_eq!(lines().await?.len(), 3);

    send(&app, "DELETE", &written.path(), Some(&written.scene.ada), None)
        .await
        .assert_no_content();

    for table in [
        "meeting_transcripts",
        "meeting_transcript_lines",
        "meeting_transcript_speakers",
        "meeting_transcript_readers",
    ] {
        let left: u64 = db::table(table).count().await?;
        assert_eq!(left, 0, "{table}");
    }
    events.assert_dispatched_where::<TranscriptDeleted>(|deleted| deleted.by == Some(written.scene.ada.member()));
    // Its sound stays: a transcript and a recording are deleted each on its own.
    let recordings: u64 = db::table("meeting_recordings").count().await?;
    assert_eq!(recordings, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_isnt_deleted_while_it_is_recorded(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    start_recording(scene.id, &scene.ada, Records::Transcript).await?;
    let transcript: i64 = db::table("meeting_transcripts").value("id").await?.unwrap();
    let path = format!("/meetings/{}/transcripts/{transcript}", scene.id);

    let refused = send(&app, "DELETE", &path, Some(&scene.ada), None).await;
    refused.assert_status(StatusCode::CONFLICT);
    assert_eq!(
        refused.json()["message"],
        "Stop the recording before you delete its transcript."
    );
    let left: u64 = db::table("meeting_transcripts").count().await?;
    assert_eq!(left, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_transcript_goes_a_year_after_its_recording_and_its_sound_a_month(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();

    app.travel((31 * 24).hours());
    app.job(laravel_rust_meetings::PruneRecordings::default())
        .await
        .assert_succeeded();
    app.job(PruneTranscripts::default()).await.assert_succeeded();
    let recordings: u64 = db::table("meeting_recordings").count().await?;
    assert_eq!(recordings, 0);
    assert_eq!(lines().await?.len(), 3);
    let recording: Option<Option<i64>> = db::table("meeting_transcripts").value("recording_id").await.map(Some)?;
    assert_eq!(recording, Some(None));

    app.travel((333 * 24).hours());
    app.job(PruneTranscripts::default()).await.assert_succeeded();
    assert_eq!(lines().await?.len(), 3, "a day before the year is up");

    app.travel(25.hours());
    app.job(PruneTranscripts::default()).await.assert_succeeded();
    assert_eq!(lines().await?, []);
    let transcripts: u64 = db::table("meeting_transcripts").count().await?;
    assert_eq!(transcripts, 0);
    events.assert_dispatched_where::<TranscriptDeleted>(|deleted| deleted.by.is_none());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_sound_waiting_to_be_written_down_outlasts_its_month(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Busy, Heard::Busy).await?;

    app.travel((31 * 24).hours());
    app.job(laravel_rust_meetings::PruneRecordings::default())
        .await
        .assert_succeeded();

    let recordings: u64 = db::table("meeting_recordings").count().await?;
    assert_eq!(recordings, 1);
    hears(&written.ada, Heard::Says(ADA_SAYS.to_vec()));
    hears(&written.grace, Heard::Says(GRACE_SAYS.to_vec()));
    written.transcribes(&app).await.assert_succeeded();
    app.job(laravel_rust_meetings::PruneRecordings::default())
        .await
        .assert_succeeded();
    let recordings: u64 = db::table("meeting_recordings").count().await?;
    assert_eq!(recordings, 0);
    assert_eq!(lines().await?.len(), 3);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_deleted_account_takes_its_lines_along(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();

    app.job(ForgetMember::new(written.scene.grace.member()))
        .await
        .assert_succeeded();

    let names: Vec<String> = lines().await?.into_iter().map(|line| line.1).collect();
    assert_eq!(names, ["Ada", "Ada"]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_search_finds_words_in_every_transcript_its_reader_may_read_alone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;

    if searches_what_the_test_wrote() {
        let found = search_transcripts(&written.scene.grace, "Morgen", None).await?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].speaker, "Grace");
        assert_eq!(found[0].title.as_deref(), Some("Review"));
        assert_eq!(found[0].line.start_ms, 12_000);
        assert_eq!(search_transcripts(&written.scene.grace, "fangen", None).await?.len(), 1);
        assert_eq!(search_transcripts(&manager, "zusammen", None).await?.len(), 1);
    }
    assert_eq!(search_transcripts(&written.lin, "Morgen", None).await?.len(), 0);
    assert_eq!(search_transcripts(&written.scene.grace, "Abend", None).await?.len(), 0);
    assert_eq!(search_transcripts(&written.scene.grace, "  ", None).await?.len(), 0);
    let too_long = search_transcripts(&written.scene.grace, &"a".repeat(201), None)
        .await
        .unwrap_err();
    assert_invalid(&too_long, "query", "Search for at most 200 characters.");

    let page = app
        .get("/meetings/transcripts?q=Morgen")
        .acting_as(&written.scene.grace)
        .header("accept", "application/json")
        .await;
    page.assert_ok();
    if searches_what_the_test_wrote() {
        assert_eq!(page.json()[0]["line"]["text"], "Guten Morgen");
    }
    app.get("/meetings/transcripts?q=Morgen").await.assert_unauthorized();
    Ok(())
}

// The search reads lines as the transcript's page does, and the log keeps it: once for each transcript a page has
// lines of, without the query.
#[laravel::test(app = crate::web::create_app)]
async fn a_search_keeps_in_the_log_each_transcript_it_read_from(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let grace = &written.scene.grace;
    let searched = |query: &str| {
        app.get(format!("/meetings/transcripts?q={query}"))
            .acting_as(grace)
            .header("accept", "application/json")
    };

    searched("Abend").await.assert_ok();
    app.get("/meetings/transcripts?q=Morgen")
        .acting_as(&written.lin)
        .header("accept", "application/json")
        .await
        .assert_ok();
    events.assert_not_dispatched::<TranscriptAccessed>();

    // Three lines of one transcript: Postgres reads `or`, SQLite finds parts of words.
    let three = match db::default_connection()?.driver() {
        db::Driver::Postgres => "Morgen%20or%20zusammen%20or%20fangen",
        _ => "en",
    };
    let page = searched(three).await;
    page.assert_ok();
    if searches_what_the_test_wrote() {
        assert_eq!(page.json().as_array().map(Vec::len), Some(3));
        events.assert_dispatched_times::<TranscriptAccessed>(1);
        events.assert_dispatched_where::<TranscriptAccessed>(|accessed| {
            accessed.transcript_id == written.transcript
                && accessed.meeting_id == written.scene.id
                && accessed.by == grace.member()
                && !accessed.downloaded
        });
    } else {
        events.assert_not_dispatched::<TranscriptAccessed>();
    }
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_is_removed_from_the_meeting_finds_nothing_of_its_transcripts_any_more(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let grace = &written.scene.grace;
    let searched = || {
        app.get("/meetings/transcripts?q=Morgen")
            .acting_as(grace)
            .header("accept", "application/json")
    };
    assert_eq!(all_transcripts(grace, None).await?.len(), 1);
    if searches_what_the_test_wrote() {
        assert_eq!(search_transcripts(grace, "Morgen", None).await?.len(), 1);
        assert_eq!(searched().await.json().as_array().map(Vec::len), Some(1));
    }

    remove(written.scene.id, &written.scene.ada, grace.member()).await?;

    // Grace was in the room, but takes no part any more: as for the recording, she reads none of it.
    assert_eq!(all_transcripts(grace, None).await?.len(), 0);
    assert_eq!(search_transcripts(grace, "Morgen", None).await?.len(), 0);
    let page = searched().await;
    page.assert_ok();
    assert_eq!(page.json(), json!([]));
    app.get(written.path()).acting_as(grace).await.assert_not_found();
    app.get(written.text_path()).acting_as(grace).await.assert_not_found();
    let room = format!("/meetings/{}/recordings", written.scene.id);
    app.get(&room).acting_as(grace).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_comes_into_the_room_while_it_is_recorded_may_read_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    report(&app, &format!("joined {} p:{}", scene.room, scene.ada.id))
        .await
        .assert_no_content();
    start_recording(scene.id, &scene.ada, Records::Transcript).await?;
    report(&app, &format!("joined {} p:{}", scene.room, scene.grace.id))
        .await
        .assert_no_content();

    let readers: Vec<i64> = db::table("meeting_transcript_readers")
        .order_by("id")
        .pluck("member_id")
        .await?;
    assert_eq!(readers, [scene.ada.id, scene.grace.id]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_sweep_queues_what_waits_to_be_written_down_once_a_run_may_have_broken_off(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let _written = Written::new(&app, Heard::Busy, Heard::Busy).await?;
    let tracks: Vec<i64> = db::table("meeting_recording_tracks").order_by("id").pluck("id").await?;
    // One job for each track.
    queue.assert_pushed_times::<TranscribeTrack>(2);
    for track in tracks.clone() {
        queue.assert_pushed_where::<TranscribeTrack>(move |pushed| pushed.track_id() == track);
    }

    app.job(SweepRecordings::default()).await.assert_succeeded();
    queue.assert_pushed_times::<TranscribeTrack>(2);

    app.travel(7.hours());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    queue.assert_pushed_times::<TranscribeTrack>(4);
    queue.assert_pushed_where::<TranscribeTrack>(|pushed| pushed.queue() == "transcripts");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_guest_consents_to_the_transcript_in_the_lobby_apart_from_the_recording(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = crate::guests::open_to_guests_and_recording().await?;
    let link = crate::guests::link(&app, &ada, id, None).await;

    app.post(&link)
        .header("accept", "application/json")
        .json(json!({ "name": "Charles", "consent": true, "recording": false, "transcript": true }))
        .await
        .assert_created();

    let kinds: Vec<String> = db::table("meeting_consents")
        .filter(col("given_at").is_not_null())
        .pluck("kind")
        .await?;
    assert_eq!(kinds, ["transcript"]);
    Ok(())
}

// A recording that only writes down asks who is in the room about the transcript and nothing about the sound; who
// comes in later is asked too, and who never comes isn't.
#[laravel::test(app = crate::web::create_app)]
async fn the_meeting_says_whom_a_transcript_asked(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let asked = async |user: &User| -> laravel::Result<(bool, bool)> {
        let present = meeting(scene.id, user).await?;
        Ok((present.asked_recording, present.asked_transcript))
    };
    let comes = async |user: &User| {
        report(&app, &format!("joined {} p:{}", scene.room, user.id))
            .await
            .assert_no_content();
    };
    comes(&scene.ada).await;
    assert_eq!(asked(&scene.ada).await?, (false, false), "nothing ran yet");

    start_recording(scene.id, &scene.ada, Records::Transcript).await?;
    comes(&scene.grace).await;
    stop_recording(scene.id, &scene.ada).await?;

    assert_eq!(asked(&scene.ada).await?, (false, true));
    assert_eq!(asked(&scene.grace).await?, (false, true), "came in while it ran");
    assert_eq!(asked(&scene.alan).await?, (false, false), "never came");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_meeting_says_what_the_reader_answered_about_the_transcript(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let path = format!("/meetings/{}", scene.id);
    let answer = |response: &laravel::testing::TestResponse| response.json()["transcript_answer"].clone();

    let before = app
        .get(&path)
        .acting_as(&scene.grace)
        .header("accept", "application/json")
        .await;
    assert_eq!(answer(&before), json!(null));
    send(
        &app,
        "PUT",
        &format!("{path}/consents/transcript"),
        Some(&scene.grace),
        None,
    )
    .await
    .assert_no_content();
    let after = app
        .get(&path)
        .acting_as(&scene.grace)
        .header("accept", "application/json")
        .await;
    assert_eq!(answer(&after), json!("given"));
    assert_eq!(after.json()["recording_answer"], json!(null));
    Ok(())
}

#[cfg(feature = "ui")]
mod pages {
    use laravel::broadcast;
    use laravel::db;
    use laravel::queue;
    use laravel::testing::prelude::*;
    use serde_json::json;

    use super::{ADA_SAYS, GRACE_SAYS, Written};
    use crate::measuring::{recording, taken};
    use crate::web::{Heard, User};
    use laravel_rust_meetings::MeetingAbility;

    #[laravel::test(app = crate::web::create_app)]
    async fn the_page_lists_every_transcript_and_searches_them_in_few_statements(
        app: Application,
    ) -> laravel::Result<()> {
        let _broadcasts = broadcast::fake();
        let _queue = queue::fake();
        let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
        written.transcribes(&app).await.assert_succeeded();
        let mara = User::may_do("Mara", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;

        let statements = recording();
        app.get("/meetings/transcripts")
            .acting_as(&mara)
            .await
            .assert_inertia()
            .component("vendor/meetings/Transcripts")
            .equals("query", "")
            .equals("hits", json!([]))
            .equals("transcripts.0.id", written.transcript.get())
            .equals("transcripts.0.state", "ready")
            .equals("transcripts.0.can_manage", false)
            .equals("meetings.0.title", "Review")
            .equals("more", false)
            .etc();
        let listed = taken(&statements);

        let found = app
            .get("/meetings/transcripts?q=Morgen")
            .acting_as(&written.scene.grace)
            .await;
        let page = found.assert_inertia();
        page.equals("query", "Morgen").equals("transcripts", json!([]));
        if crate::common::searches_what_the_test_wrote() {
            page.equals("hits.0.speaker", "Grace")
                .equals("hits.0.line.text", "Guten Morgen");
        }
        page.etc();
        let searched = taken(&statements);
        assert!(listed <= 6, "transcripts, speakers, waiting tracks, meetings: {listed}");
        assert!(searched <= 6, "the lines, the rights and the meetings: {searched}");

        app.get("/meetings/transcripts?q=Morgen")
            .acting_as(&written.lin)
            .await
            .assert_inertia()
            .equals("hits", json!([]))
            .etc();
        app.get("/meetings/transcripts").await.assert_unauthorized();
        Ok(())
    }

    #[laravel::test(app = crate::web::create_app)]
    async fn the_meeting_page_lists_its_transcripts_after_the_page(app: Application) -> laravel::Result<()> {
        let _broadcasts = broadcast::fake();
        let _queue = queue::fake();
        let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
        written.transcribes(&app).await.assert_succeeded();
        let path = format!("/meetings/{}", written.scene.id);

        app.get(&path)
            .acting_as(&written.scene.ada)
            .await
            .assert_inertia()
            .component("vendor/meetings/Show")
            .missing("transcripts")
            .equals("can_transcribe", true)
            .load_deferred_props()
            .await
            .equals("transcripts.0.id", written.transcript.get())
            .equals("transcripts.0.can_manage", true)
            .equals("transcripts.0.speakers.1.name", "Grace")
            .etc();
        let lines: u64 = db::table("meeting_transcript_lines").count().await?;
        assert_eq!(lines, 3);
        Ok(())
    }

    #[laravel::test(app = crate::web::create_app_that_cant_transcribe)]
    async fn no_page_asks_for_a_transcript_without_a_transcriber(app: Application) -> laravel::Result<()> {
        let _broadcasts = broadcast::fake();
        let (ada, id) = crate::guests::open_to_guests().await?;
        let link = crate::guests::link(&app, &ada, id, None).await;

        app.get(&link)
            .await
            .assert_inertia()
            .component("vendor/meetings/Guest")
            .equals("meeting.can_transcribe", false)
            .etc();
        app.get(format!("/meetings/{id}"))
            .acting_as(&ada)
            .await
            .assert_inertia()
            .equals("can_transcribe", false)
            .etc();
        Ok(())
    }
}

#[laravel::test(app = crate::web::create_app)]
async fn the_database_refuses_a_recording_or_track_that_keeps_nothing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Busy, Heard::Busy).await?;
    let recording = || db::table("meeting_recordings").filter(col("meeting_id").eq(written.scene.id));
    let ids: Vec<i64> = db::table("meeting_recording_tracks").order_by("id").pluck("id").await?;
    let row = |id: i64| db::table("meeting_recording_tracks").filter(col("id").eq(id));

    let nothing_asked = db::transaction(async |_| {
        recording()
            .update(laravel::db::values! { asks_sound: false, asks_transcript: false })
            .await
    })
    .await;
    assert!(nothing_asked.is_err(), "a recording that asks for nothing");
    let unknown_state = db::transaction(async |_| {
        row(ids[0])
            .update(laravel::db::values! { transcript_state: "lost" })
            .await
    })
    .await;
    assert!(unknown_state.is_err(), "a transcript state nobody knows");
    let state_without_consent = db::transaction(async |_| {
        row(ids[0])
            .update(laravel::db::values! { transcript_consent_id: None::<i64> })
            .await
    })
    .await;
    assert!(state_without_consent.is_err(), "a transcript without the consent to it");
    // Grace's track keeps no sound: without its transcript it would keep nothing.
    let for_nothing = db::transaction(async |_| {
        row(ids[1])
            .update(laravel::db::values! { transcript_state: None::<String>, transcript_consent_id: None::<i64> })
            .await
    })
    .await;
    assert!(for_nothing.is_err(), "a track that keeps nothing");

    assert_eq!(tracks().await?, [track("pending", true), track("pending", false)]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn an_agent_with_the_key_of_the_host_reads_nothing_of_their_transcripts(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let (id, ada) = (written.scene.id, &written.scene.ada);
    let agent = Agent(ada.id);

    assert_eq!(all_transcripts(&agent, None).await?.len(), 0);
    let refused = transcripts_of(id, &agent).await.unwrap_err();
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    if searches_what_the_test_wrote() {
        assert_eq!(search_transcripts(&agent, "Morgen", None).await?.len(), 0);
        assert_eq!(search_transcripts(ada, "Morgen", None).await?.len(), 1);
    }
    assert_eq!(all_transcripts(ada, None).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_search_through_two_transcripts_logs_each_of_them_once(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;
    let now = Timestamp::now();
    let second = db::table("meeting_transcripts")
        .insert_get_id(
            values! { meeting_id: written.scene.id, started_at: now, ready_at: now },
            "id",
        )
        .await?;
    let speaker = db::table("meeting_transcript_speakers")
        .insert_get_id(
            values! { transcript_id: second, attendee_kind: "person", attendee_id: written.scene.ada.id, name: "Ada" },
            "id",
        )
        .await?;
    for start in [0_i64, 1_000] {
        db::table("meeting_transcript_lines")
            .insert(values! {
                transcript_id: second,
                speaker_id: speaker,
                start_ms: start,
                end_ms: start + 500,
                text: "Morgen wieder",
            })
            .await?;
    }

    if searches_what_the_test_wrote() {
        assert_eq!(search_transcripts(&manager, "Morgen", None).await?.len(), 3);
        events.assert_dispatched_times::<TranscriptAccessed>(2);
        events.assert_dispatched_where::<TranscriptAccessed>(|a| a.transcript_id == written.transcript);
        events.assert_dispatched_where::<TranscriptAccessed>(|a| a.transcript_id == TranscriptId::new(second));
    }
    Ok(())
}
