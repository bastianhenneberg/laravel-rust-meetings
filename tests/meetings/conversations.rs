//! Recording calls and huddles, once the application lets them be: whoever takes part, is in the room and may record
//! starts it, everyone is recorded only with their own consent, and hanging up ends it.

use laravel::broadcast;
use laravel::db::{self, values};
use laravel::event;
use laravel::queue;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    CONVERSATION_NOT_RECORDED, CallAnswer, ConsentKind, MEETING_ENDED, MeetingAbility, MeetingAccount, MeetingId,
    NOT_IN_THE_ROOM, NewMeeting, ONLY_HOSTS, ONLY_WHO_RECORDS, ONLY_WHO_STARTED_IT, RecordingUnavailable, Records,
    StoreRecordings, SyncRecording, TranscribeTrack, TranscriptReady, answer_call, call, end, give_consent, hang_up,
    join, schedule, search_transcripts, start_huddle, start_recording, stop_recording, withdraw_consent,
};
use serde_json::json;

use crate::common::{count, group_of, meeting_column, room_of, searches_what_the_test_wrote};
use crate::kept::fake_mixer;
use crate::scene::attending;
use crate::web::{self, Heard, INBOX, User, fake_disks, hears, in_room, report, send};

/// A conversation that may be recorded: its meeting, its room, and the people in it.
struct Conversation {
    id: MeetingId,
    room: String,
}

impl Conversation {
    async fn of(id: MeetingId) -> laravel::Result<Self> {
        Ok(Self {
            id,
            room: room_of(id).await?,
        })
    }

    /// `ada` calls `grace`, who accepts; both are in the room with their microphones on.
    async fn call(app: &Application, ada: &User, grace: &User) -> laravel::Result<Self> {
        let conversation = Self::of(call(ada.member(), grace.member()).await?.id).await?;
        answer_call(conversation.id, grace.member(), CallAnswer::Accept).await?;
        conversation.enters(app, ada).await?;
        conversation.enters(app, grace).await?;
        Ok(conversation)
    }

    /// `starter` starts a huddle with `others`, and is in the room with their microphone on.
    async fn huddle(app: &Application, starter: &User, others: &[&User]) -> laravel::Result<Self> {
        let group = group_of(starter, others).await?;
        let huddle = Self::of(start_huddle(group, starter.member()).await?.meeting.id).await?;
        huddle.enters(app, starter).await?;
        Ok(huddle)
    }

    /// `user` joins, and the media server reports them in the room.
    async fn enters(&self, app: &Application, user: &User) -> laravel::Result<()> {
        join(self.id, user).await?;
        let attendee = attending(user);
        report(app, &format!("joined {} {attendee}", self.room))
            .await
            .assert_no_content();
        in_room(&self.room, |room| {
            room.microphones.push(laravel_rust_meetings::Microphone {
                attendee,
                track: laravel_rust_meetings::TrackId::new(format!("{}-{}", user.name, self.room)),
            });
        });
        Ok(())
    }

    /// The media server reports that `user` left the room.
    async fn leaves(&self, app: &Application, user: &User) {
        report(app, &format!("left {} {}", self.room, attending(user)))
            .await
            .assert_no_content();
    }

    async fn sync(&self, app: &Application) {
        app.job(SyncRecording::of(self.id)).await.assert_succeeded();
    }

    async fn consents(&self, user: &User) -> laravel::Result<()> {
        give_consent(self.id, attending(user), ConsentKind::Recording).await
    }

    /// Whose microphones the media server records.
    fn recorded(&self) -> Vec<String> {
        let suffix = format!("-{}", self.room);
        in_room(&self.room, |room| {
            room.captures
                .iter()
                .map(|capture| capture.track.as_str().trim_end_matches(&suffix).to_owned())
                .collect()
        })
    }

    fn recording(&self) -> String {
        format!("/meetings/{}/recording", self.id)
    }

    /// `starter` records sound and transcript of `heard`, the people in the room, who consent to both, and stops; both
    /// are kept, with everyone's name said once.
    async fn is_kept(&self, app: &Application, starter: &User, heard: &[&User]) -> laravel::Result<()> {
        for user in heard {
            for kind in [ConsentKind::Recording, ConsentKind::Transcript] {
                give_consent(self.id, attending(user), kind).await?;
            }
        }
        start_recording(self.id, starter, Records::SoundAndTranscript).await?;
        self.sync(app).await;
        let files = in_room(&self.room, |room| room.files.clone());
        assert_eq!(files.len(), heard.len());
        for (file, user) in files.iter().zip(heard) {
            let sound = format!("{}: {};", self.room, user.name);
            hears(&sound, Heard::Says(vec![(1000, 2000, "Hallo")]));
            storage::disk(INBOX)?.put(file, sound).await?;
        }
        stop_recording(self.id, starter).await?;
        self.sync(app).await;
        app.job(StoreRecordings::of(self.id)).await.assert_succeeded();
        let tracks: Vec<i64> = db::table("meeting_recording_tracks")
            .filter(db::col("transcript_state").eq("pending"))
            .pluck("id")
            .await?;
        for track in tracks {
            app.job(TranscribeTrack::of(track)).await.assert_succeeded();
        }
        Ok(())
    }

    /// Where the only recording and the only transcript are.
    async fn kept(&self) -> laravel::Result<[String; 2]> {
        let id = |table: &str| db::table(table).value::<i64>("id");
        Ok([
            format!(
                "/meetings/{}/recordings/{}",
                self.id,
                id("meeting_recordings").await?.unwrap()
            ),
            format!(
                "/meetings/{}/transcripts/{}",
                self.id,
                id("meeting_transcripts").await?.unwrap()
            ),
        ])
    }
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn the_callee_records_a_call_and_only_who_consents_is_heard(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    called.consents(&grace).await?;

    send(&app, "POST", &called.recording(), Some(&grace), None)
        .await
        .assert_ok()
        .assert_json_path("state", "running");
    called.sync(&app).await;

    // Ada is shown the recording and hasn't answered: only Grace is recorded.
    assert_eq!(called.recorded(), ["Grace"]);
    assert!(in_room(&called.room, |room| room.notice.recording.is_some()));

    called.consents(&ada).await?;
    called.sync(&app).await;
    assert_eq!(called.recorded(), ["Grace", "Ada"]);

    withdraw_consent(called.id, attending(&ada), ConsentKind::Recording).await?;
    called.sync(&app).await;
    assert_eq!(called.recorded(), ["Grace"]);
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn starting_takes_the_right_a_place_in_the_conversation_and_being_in_its_room(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let stranger = User::recorder("Alan").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    let path = called.recording();

    send(&app, "POST", &path, None, None).await.assert_unauthorized();
    // Ada called and hosts it, and may not record.
    send(&app, "POST", &path, Some(&ada), None).await.assert_forbidden();
    send(&app, "POST", &path, Some(&stranger), None)
        .await
        .assert_not_found();
    send(
        &app,
        "POST",
        &path,
        Some(&grace),
        Some(json!({ "records": "pictures" })),
    )
    .await
    .assert_unprocessable();
    called.leaves(&app, &grace).await;
    send(&app, "POST", &path, Some(&grace), None)
        .await
        .assert_status(409)
        .assert_json_path("message", NOT_IN_THE_ROOM);
    assert_eq!(count("meeting_recordings").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn whoever_hosts_or_may_record_stops_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let alan = User::recorder("Alan").await?;
    let eve = User::using("Eve").await?;
    let stranger = User::recorder("Mallory").await?;
    let huddle = Conversation::huddle(&app, &ada, &[&grace, &alan, &eve]).await?;
    for user in [&grace, &alan, &eve] {
        huddle.enters(&app, user).await?;
    }
    let path = huddle.recording();

    // The starter of the recording leaves, and it goes on.
    start_recording(huddle.id, &grace, Records::Sound).await?;
    huddle.leaves(&app, &grace).await;
    assert_eq!(running().await?, 1);
    send(&app, "DELETE", &path, None, None).await.assert_unauthorized();
    send(&app, "DELETE", &path, Some(&stranger), None)
        .await
        .assert_not_found();
    send(&app, "DELETE", &path, Some(&eve), None)
        .await
        .assert_forbidden()
        .assert_json_path("message", ONLY_WHO_RECORDS);
    assert_eq!(running().await?, 1);

    for (starter, stopper) in [(&alan, &alan), (&alan, &ada)] {
        send(&app, "DELETE", &path, Some(stopper), None)
            .await
            .assert_no_content();
        assert_eq!(running().await?, 0);
        start_recording(huddle.id, starter, Records::Sound).await?;
    }
    Ok(())
}

/// How many recordings run.
async fn running() -> laravel::Result<u64> {
    db::table("meeting_recordings")
        .filter(db::col("state").eq("running"))
        .count()
        .await
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn one_recording_runs_at_a_time_and_a_second_start_hears_who_started_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    let huddle = Conversation::huddle(&app, &ada, &[&grace]).await?;
    huddle.enters(&app, &grace).await?;

    for conversation in [&called, &huddle] {
        let path = conversation.recording();
        send(&app, "POST", &path, Some(&grace), None).await.assert_ok();
        for second in [&ada, &grace] {
            send(&app, "POST", &path, Some(second), None)
                .await
                .assert_status(409)
                .assert_json_path("message", "A recording is already running, started by Grace.");
        }
        assert_eq!(running().await?, 1);
        send(&app, "DELETE", &path, Some(&grace), None)
            .await
            .assert_no_content();
        send(&app, "POST", &path, Some(&ada), None).await.assert_ok();
        send(&app, "DELETE", &path, Some(&ada), None).await.assert_no_content();
    }
    assert_eq!(count("meeting_recordings").await?, 4);
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn hanging_up_ends_the_recording_with_the_call(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    called.consents(&grace).await?;
    start_recording(called.id, &grace, Records::Sound).await?;
    called.sync(&app).await;
    assert_eq!(called.recorded(), ["Grace"]);

    hang_up(called.id, ada.member()).await?;
    called.sync(&app).await;

    assert_eq!(called.recorded(), [] as [&str; 0]);
    assert_eq!(running().await?, 0);
    send(&app, "POST", &called.recording(), Some(&grace), None)
        .await
        .assert_status(409)
        .assert_json_path("message", MEETING_ENDED);
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn who_started_the_recording_hears_that_it_is_interrupted(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    called.consents(&grace).await?;
    start_recording(called.id, &grace, Records::Sound).await?;
    in_room(&called.room, |room| room.refuses = Some("record"));

    called.sync(&app).await;

    broadcasts.assert_broadcasted_where::<RecordingUnavailable>(|event| {
        [&ada, &grace].iter().all(|user| {
            event
                .channels
                .contains(&format!("private-meetings.members.person.{}", user.id))
        })
    });
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn a_scheduled_meeting_is_still_recorded_by_its_hosts_alone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let review = NewMeeting::titled(Title::parse("Review")?)
        .with_members([grace.member()])
        .allowing_recording();
    let review = Conversation::of(schedule(ada.member(), review).await?.id).await?;
    review.enters(&app, &grace).await?;

    for method in ["POST", "DELETE"] {
        send(&app, method, &review.recording(), Some(&grace), None)
            .await
            .assert_forbidden()
            .assert_json_path("message", ONLY_HOSTS);
    }
    assert_eq!(count("meeting_recordings").await?, 0);
    Ok(())
}

/// The calls and huddles from before the application let them be recorded stay as they were.
#[laravel::test(app = web::create_app_that_records_conversations)]
async fn a_call_that_began_without_recording_stays_without(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    db::table("meetings")
        .update(values! { allows_recording: false })
        .await?;

    send(&app, "POST", &called.recording(), Some(&ada), None)
        .await
        .assert_forbidden()
        .assert_json_path("message", CONVERSATION_NOT_RECORDED);
    let consent = format!("/meetings/{}/consents/recording", called.id);
    send(&app, "PUT", &consent, Some(&grace), None)
        .await
        .assert_forbidden()
        .assert_json_path("message", CONVERSATION_NOT_RECORDED);
    assert_eq!(count("meeting_consents").await?, 0);
    Ok(())
}

async fn neither_a_call_nor_a_huddle_is_recordable() -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;
    end(called.id, &ada).await?;
    let huddle = start_huddle(group_of(&ada, &[&grace]).await?, ada.member()).await?;

    for id in [called.id, huddle.meeting.id] {
        assert_eq!(meeting_column::<bool>(id, "allows_recording").await?, Some(false));
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn without_the_applications_word_no_conversation_is_recordable(_app: Application) -> laravel::Result<()> {
    neither_a_call_nor_a_huddle_is_recordable().await
}

#[laravel::test(app = web::create_app_that_cant_record_conversations)]
async fn without_a_recording_service_no_conversation_is_recordable(_app: Application) -> laravel::Result<()> {
    neither_a_call_nor_a_huddle_is_recordable().await
}

/// Ada called, so she hosts the call; Grace recorded it. Mia manages recordings, and took no part.
#[laravel::test(app = web::create_app_that_records_conversations)]
async fn whoever_started_a_recording_or_manages_them_downloads_and_deletes_it(app: Application) -> laravel::Result<()> {
    let (_disks, _mixer) = (fake_disks(), fake_mixer());
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let stranger = User::recorder("Alan").await?;
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;

    for deletes in [&grace, &manager] {
        let called = Conversation::call(&app, &ada, &grace).await?;
        called.is_kept(&app, &grace, &[&ada, &grace]).await?;
        let kept = called.kept().await?;

        for (list, user, manages) in [
            ("recordings", &ada, false),
            ("recordings", &grace, true),
            ("transcripts", &ada, false),
            ("transcripts", &grace, true),
        ] {
            send(
                &app,
                "GET",
                &format!("/meetings/{}/{list}", called.id),
                Some(user),
                None,
            )
            .await
            .assert_ok()
            .assert_json_path("0.can_manage", manages);
        }
        // Everyone who was in the room listens; the sound to keep is only for who may delete it, too.
        let audio = format!("{}/audio", kept[0]);
        app.get(&audio).acting_as(&ada).await.assert_ok();
        let download = format!("{audio}?download=1");
        app.get(&download)
            .acting_as(&ada)
            .header("accept", "application/json")
            .await
            .assert_forbidden()
            .assert_json_path("message", ONLY_WHO_STARTED_IT);
        app.get(&download).acting_as(deletes).await.assert_ok();

        for path in &kept {
            send(&app, "DELETE", path, None, None).await.assert_unauthorized();
            send(&app, "DELETE", path, Some(&stranger), None)
                .await
                .assert_not_found();
            send(&app, "DELETE", path, Some(&ada), None)
                .await
                .assert_forbidden()
                .assert_json_path("message", ONLY_WHO_STARTED_IT);
        }
        assert_eq!(
            [count("meeting_recordings").await?, count("meeting_transcripts").await?],
            [1, 1]
        );
        // The transcript outlives its recording, and still belongs to whoever started it.
        for path in &kept {
            send(&app, "DELETE", path, Some(deletes), None)
                .await
                .assert_no_content();
        }
        assert_eq!(
            [count("meeting_recordings").await?, count("meeting_transcripts").await?],
            [0, 0]
        );
        hang_up(called.id, ada.member()).await?;
    }
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn whoever_recorded_a_call_withdraws_a_consent_on_request_and_who_called_doesnt(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let called = Conversation::call(&app, &ada, &grace).await?;
    called.consents(&ada).await?;
    called.consents(&grace).await?;
    let of = |user: &User| format!("/meetings/{}/participants/p:{}/consents/recording", called.id, user.id);
    let withdrawn = || async {
        db::table("meeting_consents")
            .filter(db::col("withdrawn_at").is_not_null())
            .count()
            .await
    };

    // Nobody recorded anything yet.
    send(&app, "DELETE", &of(&ada), Some(&grace), None)
        .await
        .assert_forbidden();
    start_recording(called.id, &grace, Records::Sound).await?;
    send(&app, "DELETE", &of(&grace), Some(&ada), None)
        .await
        .assert_forbidden()
        .assert_json_path("message", ONLY_WHO_STARTED_IT);
    assert_eq!(withdrawn().await?, 0);

    send(&app, "DELETE", &of(&ada), Some(&grace), None)
        .await
        .assert_no_content();

    assert_eq!(withdrawn().await?, 1);
    called.sync(&app).await;
    assert_eq!(called.recorded(), ["Grace"]);
    Ok(())
}

/// Starting a huddle makes no one the reader of what is said in it after they left.
#[laravel::test(app = web::create_app_that_records_conversations)]
async fn who_started_the_huddle_and_left_before_the_recording_neither_hears_nor_reads_it(
    app: Application,
) -> laravel::Result<()> {
    let (_disks, _mixer) = (fake_disks(), fake_mixer());
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let alan = User::using("Alan").await?;
    let huddle = Conversation::huddle(&app, &ada, &[&grace, &alan]).await?;
    huddle.leaves(&app, &ada).await;
    in_room(&huddle.room, |room| room.microphones.clear());
    huddle.enters(&app, &grace).await?;
    huddle.enters(&app, &alan).await?;

    huddle.is_kept(&app, &grace, &[&grace, &alan]).await?;

    events.assert_dispatched_where::<TranscriptReady>(|ready| ready.recipients == [grace.member(), alan.member()]);
    for list in ["recordings", "transcripts"] {
        let path = format!("/meetings/{}/{list}", huddle.id);
        let listed = |user| send(&app, "GET", &path, Some(user), None);
        assert_eq!(listed(&ada).await.json(), json!([]), "{list}");
        assert_eq!(listed(&alan).await.json().as_array().map(Vec::len), Some(1), "{list}");
    }
    for path in huddle.kept().await? {
        send(&app, "DELETE", &path, Some(&ada), None).await.assert_not_found();
    }
    assert_eq!(search_transcripts(&ada, "Hallo", None).await?.len(), 0);
    if searches_what_the_test_wrote() {
        assert_eq!(search_transcripts(&alan, "Hallo", None).await?.len(), 2);
    }
    Ok(())
}
