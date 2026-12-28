//! What a meeting keeps of a recording: its tracks encrypted, one mix of them, who may listen to it, download and
//! delete it, and that it goes when its time is up or someone withdraws.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event;
use laravel::process::{self, Invocation};
use laravel::queue;
use laravel::storage::{self, FakeDisk};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ConsentKind, MeetingAbility, MeetingAccount, NewMeeting, PruneRecordings, RecordingAccessed, RecordingDeleted,
    RecordingId, StoreRecordings, SweepRecordings, TrackLost, meeting, schedule, stop_recording, withdraw_consent,
};
use serde_json::json;

use crate::common::count;
use crate::scene::{Scene, attending, states};
use crate::web::{INBOX, STORE, User, fake_disks, in_room, report, send};

/// What a track holds that the fake ffmpeg can't read.
const UNREADABLE: &str = "not a sound;";

/// What the fake ffmpeg writes: the decrypted tracks one after the other, so that a test sees what went in. An input
/// that holds [`UNREADABLE`] fails it, as a mix and when read alone (to `-`, which writes nothing).
pub fn fake_mixer() -> process::ProcessFake {
    process::fake().with("ffmpeg *", |ran: &Invocation| -> process::FakeResult {
        let arguments: Vec<String> = ran
            .arguments()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        let mut mixed = Vec::new();
        for pair in arguments.windows(2) {
            if pair[0] == "-i" {
                mixed.extend(std::fs::read(&pair[1]).unwrap());
            }
        }
        if String::from_utf8_lossy(&mixed).contains(UNREADABLE) {
            return process::result()
                .exit_code(1)
                .error_output("Invalid data found when processing input");
        }
        let target = arguments.last().unwrap();
        if target != "-" {
            std::fs::write(target, mixed).unwrap();
        }
        "".into()
    })
}

/// Changes the last byte of the sealed file `file` on the store disk, as a failing disk would.
pub async fn damage(file: &str) -> laravel::Result<()> {
    let mut bytes = storage::disk(STORE)?.get(file).await?.to_vec();
    if let Some(last) = bytes.last_mut() {
        *last ^= 1;
    }
    storage::disk(STORE)?.put(file, bytes).await.map(drop)
}

/// A recording Ada made of herself and Grace while both were in the room, stopped and kept. Alan, who takes part too,
/// came and went before it started; Lin, invited as well, never came.
pub struct Kept {
    pub scene: Scene,
    pub lin: User,
    pub recording: RecordingId,
    inbox: FakeDisk,
    store: FakeDisk,
    mixer: process::ProcessFake,
}

impl Kept {
    pub async fn new(app: &Application) -> laravel::Result<Self> {
        Self::leaving_out(app, &[]).await
    }

    /// The same, with the files of `missing` never written by the media server.
    async fn leaving_out(app: &Application, missing: &[&str]) -> laravel::Result<Self> {
        Self::writing(app, |name| {
            (!missing.contains(&name)).then(|| format!("sound of {name};"))
        })
        .await
    }

    /// The same, with what the media server wrote for Ada and for Grace: no file at all for `None`.
    async fn writing(app: &Application, sound: impl Fn(&str) -> Option<String>) -> laravel::Result<Self> {
        let (inbox, store) = fake_disks();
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
        report(app, &format!("left {room} p:{}", scene.alan.id))
            .await
            .assert_no_content();
        let (ada, grace) = (attending(&scene.ada), attending(&scene.grace));
        scene.microphone(ada, "ada");
        scene.microphone(grace, "grace");
        scene.consents(ada).await?;
        scene.consents(grace).await?;
        scene.starts(app).await?;
        for file in in_room(&room, |room| room.files.clone()) {
            let whose = in_room(&room, |room| room.files.iter().position(|written| *written == file)).unwrap();
            if let Some(sound) = sound(["ada", "grace"][whose]) {
                storage::disk(INBOX)?.put(&file, sound).await?;
            }
        }
        stop_recording(scene.id, &scene.ada).await?;
        scene.sync(app).await;
        app.job(StoreRecordings::of(scene.id)).await.assert_succeeded();
        let recording = RecordingId::new(db::table("meeting_recordings").value("id").await?.unwrap());
        Ok(Self {
            scene,
            lin,
            recording,
            inbox,
            store,
            mixer,
        })
    }

    fn audio(&self) -> String {
        format!("/meetings/{}/recordings/{}/audio", self.scene.id, self.recording.get())
    }

    async fn listens(&self, app: &Application, user: &User) -> TestResponse {
        app.get(self.audio()).acting_as(user).await
    }

    async fn reads(&self, app: &Application, user: &User, range: &str) -> TestResponse {
        app.get(self.audio()).acting_as(user).header("range", range).await
    }

    async fn downloads(&self, app: &Application, user: &User) -> TestResponse {
        app.get(format!("{}?download=1", self.audio())).acting_as(user).await
    }

    async fn deletes(&self, app: &Application, user: Option<&User>) -> TestResponse {
        let path = format!("/meetings/{}/recordings/{}", self.scene.id, self.recording.get());
        send(app, "DELETE", &path, user, None).await
    }

    /// The media server reports that it is done with the file of a track in `state`.
    async fn reports_written(&self, app: &Application, state: &str) -> laravel::Result<()> {
        let track = |column: &str| {
            db::table("meeting_recording_tracks")
                .filter(col("state").eq(state))
                .value::<String>(column)
        };
        let (capture, track) = (
            track("capture_id").await?.unwrap(),
            track("media_track_id").await?.unwrap(),
        );
        report(app, &format!("over {} {capture} {track}", self.scene.room))
            .await
            .assert_no_content();
        Ok(())
    }

    /// The files kept on the store disk.
    pub async fn kept_files(&self) -> laravel::Result<Vec<String>> {
        files(STORE).await
    }
}

pub async fn files(disk: &str) -> laravel::Result<Vec<String>> {
    use laravel::stream::StreamExt;
    let mut found = Vec::new();
    let mut entries = storage::disk(disk)?.all_files("");
    while let Some(entry) = entries.next().await {
        found.push(entry?);
    }
    found.sort();
    Ok(found)
}

#[laravel::test(app = crate::web::create_app)]
async fn a_stopped_recording_is_kept_encrypted_and_mixed_and_its_plain_files_go(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;

    assert_eq!(states().await?, ["stored", "stored"]);
    assert_eq!(files(INBOX).await?, Vec::<String>::new());
    let stored = kept.kept_files().await?;
    assert_eq!(stored.len(), 3);
    for file in &stored {
        assert!(file.starts_with(&format!("{}/", kept.recording.get())), "{file}");
        let bytes = storage::disk(STORE)?.get(file).await?;
        assert!(!String::from_utf8_lossy(&bytes).contains("sound of"), "{file}");
    }
    let keys: Vec<String> = db::table("meeting_recording_tracks").pluck("key").await?;
    assert!(
        keys.iter()
            .all(|key| !key.is_empty() && laravel::crypt::decrypt_string(key).is_ok())
    );
    kept.mixer.assert_ran_where(|ran| {
        ran.command().contains("adelay=")
            && ran.command().contains("amix=inputs=2")
            && ran.command().contains("libopus")
    });

    let heard = kept.listens(&app, &kept.scene.ada).await;
    heard
        .assert_ok()
        .assert_header("content-type", "audio/ogg")
        .assert_header("accept-ranges", "bytes")
        .assert_header("cache-control", "private, no-store");
    assert_eq!(heard.text(), "sound of ada;sound of grace;");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_was_in_the_room_while_it_ran_listens_and_nobody_else(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;
    let stranger = User::recorder("Sam").await?;

    // Grace heard Ada while it ran, Ada's voice in it included.
    kept.listens(&app, &kept.scene.grace).await.assert_ok();
    // Alan left before it started, Lin never came, Sam has no part in the meeting.
    kept.listens(&app, &kept.scene.alan).await.assert_not_found();
    kept.listens(&app, &kept.lin).await.assert_not_found();
    kept.listens(&app, &stranger).await.assert_not_found();
    // Who may manage recordings listens to every one.
    kept.listens(&app, &manager).await.assert_ok();
    app.get(kept.audio()).await.assert_unauthorized();

    let joined: Option<laravel::time::Timestamp> = db::table("meeting_participants")
        .filter(col("member_id").eq(kept.lin.id))
        .value("joined_at")
        .await?;
    assert_eq!(joined, None);
    Ok(())
}

// A recording asks only who is in the room while it runs, and only for what it keeps; the meeting says so to each, and
// once the recording is deleted, nothing of it is left to say anything about.
#[laravel::test(app = crate::web::create_app)]
async fn the_meeting_says_whom_its_recording_asked(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let asked = async |user: &User| -> laravel::Result<(bool, bool)> {
        let json = app
            .get(format!("/meetings/{}", kept.scene.id))
            .acting_as(user)
            .header("accept", "application/json")
            .await
            .assert_ok()
            .json();
        Ok((
            json["asked_recording"].as_bool().unwrap(),
            json["asked_transcript"].as_bool().unwrap(),
        ))
    };

    assert_eq!(asked(&kept.scene.ada).await?, (true, false));
    assert_eq!(asked(&kept.scene.grace).await?, (true, false));
    assert_eq!(asked(&kept.scene.alan).await?, (false, false), "left before it ran");
    assert_eq!(asked(&kept.lin).await?, (false, false), "never came");

    kept.deletes(&app, Some(&kept.scene.ada)).await.assert_no_content();

    assert_eq!(asked(&kept.scene.ada).await?, (false, false));
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_recording_asks_nothing_in_another_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let ada = &kept.scene.ada;
    let next = NewMeeting::titled(Title::parse("Next")?)
        .with_members([kept.scene.grace.member()])
        .allowing_recording();
    let next = schedule(ada.member(), next).await?.id;
    db::table("meeting_recordings")
        .insert(values! {
            meeting_id: next,
            state: "ended",
            asks_sound: true,
            started_by_kind: "person",
            started_by_id: ada.id,
            started_at: laravel::time::Timestamp::now(),
            ended_at: laravel::time::Timestamp::now(),
        })
        .await?;

    let present = meeting(next, ada).await?;

    assert_eq!(
        (present.asked_recording, present.asked_transcript),
        (false, false),
        "Ada was in the room of the first"
    );
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn who_comes_in_while_it_runs_listens_too(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (_inbox, _store) = fake_disks();
    let _mixer = fake_mixer();
    let scene = Scene::new().await?;
    let room = scene.room.clone();
    report(&app, &format!("joined {room} p:{}", scene.ada.id))
        .await
        .assert_no_content();
    scene.starts(&app).await?;
    report(&app, &format!("joined {room} p:{}", scene.grace.id))
        .await
        .assert_no_content();
    stop_recording(scene.id, &scene.ada).await?;

    let listeners: Vec<i64> = db::table("meeting_recording_listeners")
        .order_by("member_id")
        .pluck("member_id")
        .await?;
    assert_eq!(listeners, [scene.ada.id, scene.grace.id]);
    // Coming in after it stopped gives no ear to it.
    report(&app, &format!("joined {room} p:{}", scene.alan.id))
        .await
        .assert_no_content();
    assert_eq!(count("meeting_recording_listeners").await?, 2);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn only_a_host_or_a_manager_downloads(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let kept = Kept::new(&app).await?;
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;

    kept.downloads(&app, &kept.scene.grace).await.assert_forbidden();
    for user in [&kept.scene.ada, &manager] {
        let file = kept.downloads(&app, user).await;
        file.assert_ok().assert_header(
            "content-disposition",
            &format!("attachment; filename=\"recording-{}.ogg\"", kept.recording.get()),
        );
        assert_eq!(file.text(), "sound of ada;sound of grace;");
    }
    events.assert_dispatched_where::<RecordingAccessed>(|accessed| {
        accessed.by == manager.member() && accessed.downloaded
    });
    events.assert_dispatched_times::<RecordingAccessed>(2);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_sound_is_read_from_any_point_as_a_player_asks(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let kept = Kept::new(&app).await?;
    let ada = &kept.scene.ada;
    let sound = "sound of ada;sound of grace;";
    let len = sound.len();

    let part = kept.reads(&app, ada, "bytes=9-11").await;
    part.assert_status(206)
        .assert_header("content-range", &format!("bytes 9-11/{len}"))
        .assert_header("content-length", "3");
    assert_eq!(part.text(), "ada");
    let end = kept.reads(&app, ada, "bytes=-6").await;
    end.assert_status(206);
    assert_eq!(end.text(), "grace;");
    let rest = kept.reads(&app, ada, &format!("bytes={}-", len - 1)).await;
    assert_eq!(rest.text(), ";");
    kept.reads(&app, ada, &format!("bytes={len}-"))
        .await
        .assert_status(416)
        .assert_header("content-range", &format!("bytes */{len}"));
    let several = kept.reads(&app, ada, "bytes=0-1,4-5").await;
    several.assert_ok();
    assert_eq!(several.text(), sound);

    // Listening once is kept once: a player that seeks asks again, from the middle.
    events.assert_dispatched_times::<RecordingAccessed>(1);
    kept.reads(&app, ada, "bytes=0-").await.assert_status(206);
    events.assert_dispatched_times::<RecordingAccessed>(2);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_host_deletes_a_recording_with_every_file_and_row(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let kept = Kept::new(&app).await?;
    let manager = User::may_do("Mia", &[MeetingAbility::Use]).await?;

    kept.deletes(&app, None).await.assert_unauthorized();
    kept.deletes(&app, Some(&manager)).await.assert_not_found();
    kept.deletes(&app, Some(&kept.scene.alan)).await.assert_not_found();
    kept.deletes(&app, Some(&kept.scene.grace)).await.assert_forbidden();
    send(
        &app,
        "DELETE",
        &format!("/meetings/{}/recordings/0", kept.scene.id),
        Some(&kept.scene.ada),
        None,
    )
    .await
    .assert_not_found();
    assert_eq!(kept.kept_files().await?.len(), 3);

    kept.deletes(&app, Some(&kept.scene.ada)).await.assert_no_content();

    assert_eq!(kept.kept_files().await?, Vec::<String>::new());
    for table in [
        "meeting_recordings",
        "meeting_recording_tracks",
        "meeting_recording_listeners",
    ] {
        assert_eq!(count(table).await?, 0, "{table}");
    }
    // What was consented to, and when, stays.
    assert_eq!(count("meeting_consents").await?, 2);
    events.assert_dispatched_where::<RecordingDeleted>(|deleted| deleted.by == Some(kept.scene.ada.member()));
    kept.listens(&app, &kept.scene.ada).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_mix_written_while_its_recording_is_deleted_is_left_to_the_prune(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let late = format!("{}/mix-{}.sealed", kept.recording.get(), "l".repeat(32));
    storage::disk(STORE)?.put(&late, "a mix that finished just now").await?;

    kept.deletes(&app, Some(&kept.scene.ada)).await.assert_no_content();
    assert_eq!(kept.kept_files().await?, [late]);

    app.travel(2.hours());
    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(kept.kept_files().await?, Vec::<String>::new());
    assert!(
        !storage::disk(STORE)?
            .directory_exists(&kept.recording.get().to_string())
            .await?
    );
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_running_recording_isnt_deleted(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (_inbox, _store) = fake_disks();
    let scene = Scene::new().await?;
    scene.starts(&app).await?;
    let recording: i64 = db::table("meeting_recordings").value("id").await?.unwrap();

    let refused = send(
        &app,
        "DELETE",
        &format!("/meetings/{}/recordings/{recording}", scene.id),
        Some(&scene.ada),
        None,
    )
    .await;

    refused
        .assert_status(409)
        .assert_json_path("message", "Stop the recording before you delete it.");
    assert_eq!(count("meeting_recordings").await?, 1);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_withdrawal_deletes_the_track_and_the_rest_is_mixed_anew(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let before = kept.kept_files().await?;

    withdraw_consent(kept.scene.id, attending(&kept.scene.grace), ConsentKind::Recording).await?;
    queue.assert_pushed::<StoreRecordings>();
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["stored"]);
    let after = kept.kept_files().await?;
    assert_eq!(after.len(), 2);
    // Grace's track and the mix with her voice are gone, not only hidden.
    assert_eq!(before.iter().filter(|file| after.contains(file)).count(), 1);
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    assert_eq!(kept.mixer.ran().len(), 2);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_host_withdraws_a_consent_on_the_attendees_request(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let (m, grace, ada) = (kept.scene.id, &kept.scene.grace, &kept.scene.ada);
    let path = |member: &User, kind: &str| format!("/meetings/{m}/participants/p:{}/consents/{kind}", member.id);

    send(&app, "DELETE", &path(grace, "recording"), None, None)
        .await
        .assert_unauthorized();
    send(&app, "DELETE", &path(grace, "recording"), Some(&kept.lin), None)
        .await
        .assert_forbidden();
    send(
        &app,
        "DELETE",
        &path(grace, "recording"),
        Some(&User::recorder("Sam").await?),
        None,
    )
    .await
    .assert_not_found();
    // A path that names no kind of consent, or nobody, names nothing.
    send(&app, "DELETE", &path(grace, "minutes"), Some(ada), None)
        .await
        .assert_not_found();
    send(
        &app,
        "DELETE",
        &format!("/meetings/{m}/participants/nobody/consents/recording"),
        Some(ada),
        None,
    )
    .await
    .assert_not_found();
    send(&app, "DELETE", &path(&kept.lin, "recording"), Some(ada), None)
        .await
        .assert_not_found();
    assert_eq!(count("meeting_consent_answers").await?, 2);

    send(&app, "DELETE", &path(grace, "recording"), Some(ada), None)
        .await
        .assert_no_content();

    let withdrawn: Vec<(String, String, i64)> = db::table("meeting_consent_answers")
        .select(["answer", "by_kind", "by_id"])
        .filter(col("answer").eq("withdrawn"))
        .get()
        .await?;
    assert_eq!(withdrawn, [("withdrawn".to_owned(), "person".to_owned(), ada.id)]);
    queue.assert_pushed::<StoreRecordings>();
    app.job(StoreRecordings::of(m)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored"]);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_file_that_never_comes_is_waited_for_and_then_lost(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let events = event::fake();
    let kept = Kept::leaving_out(&app, &["grace"]).await?;

    assert_eq!(states().await?, ["stored", "ended"]);
    kept.mixer.assert_nothing_ran();
    let stores = queue.pushed::<StoreRecordings>().len();
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored", "ended"], "a file on its way is waited for");
    assert_eq!(
        queue.pushed::<StoreRecordings>().len(),
        stores,
        "by the sweep, not by the job itself"
    );

    app.travel(2.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    queue.assert_pushed_times::<StoreRecordings>(stores + 1);
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["stored", "lost"]);
    events.assert_dispatched_where::<TrackLost>(|lost| lost.attendee == attending(&kept.scene.grace));
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    let listed = send(
        &app,
        "GET",
        &format!("/meetings/{}/recordings", kept.scene.id),
        Some(&kept.scene.ada),
        None,
    )
    .await;
    listed.assert_ok();
    assert_eq!(listed.json()[0]["state"], "ready");
    assert_eq!(listed.json()[0]["missing_parts"], true);
    assert_eq!(
        listed.json()[0]["recorded"],
        json!([format!("p:{}", kept.scene.ada.id)])
    );
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn an_empty_file_is_lost_and_the_rest_is_mixed_without_a_run_again(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let events = event::fake();
    let kept = Kept::writing(&app, |name| {
        Some(if name == "ada" {
            "sound of ada;".to_owned()
        } else {
            String::new()
        })
    })
    .await?;

    assert_eq!(
        states().await?,
        ["stored", "ended"],
        "an empty file may still be on its way"
    );
    app.travel(2.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["stored", "lost"]);
    events.assert_dispatched_where::<TrackLost>(|lost| lost.attendee == attending(&kept.scene.grace));
    assert_eq!(files(INBOX).await?, Vec::<String>::new(), "the empty file goes with it");
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    let listed = send(
        &app,
        "GET",
        &format!("/meetings/{}/recordings", kept.scene.id),
        Some(&kept.scene.ada),
        None,
    )
    .await;
    assert_eq!(listed.json()[0]["state"], "ready");
    assert_eq!(listed.json()[0]["missing_parts"], true);
    let stores = queue.pushed::<StoreRecordings>().len();
    app.travel(10.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    assert_eq!(
        queue.pushed::<StoreRecordings>().len(),
        stores,
        "the empty file is no late one"
    );
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_that_cant_be_read_is_lost_and_the_rest_is_mixed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let events = event::fake();
    let kept = Kept::writing(&app, |name| {
        Some(if name == "ada" {
            "sound of ada;".to_owned()
        } else {
            UNREADABLE.to_owned()
        })
    })
    .await?;

    assert_eq!(states().await?, ["stored", "lost"]);
    events.assert_dispatched_where::<TrackLost>(|lost| lost.attendee == attending(&kept.scene.grace));
    assert_eq!(
        kept.kept_files().await?.len(),
        1,
        "Grace's unreadable file is deleted, nothing is mixed yet"
    );
    queue.assert_pushed::<StoreRecordings>();
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    let listed = send(
        &app,
        "GET",
        &format!("/meetings/{}/recordings", kept.scene.id),
        Some(&kept.scene.ada),
        None,
    )
    .await;
    assert_eq!(listed.json()[0]["state"], "ready");
    assert_eq!(listed.json()[0]["missing_parts"], true);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_track_whose_seal_broke_on_the_disk_is_lost_but_kept_and_tried_no_more(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let kept = Kept::new(&app).await?;
    let sealed: Vec<String> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("sealed_file")
        .await?;
    damage(&sealed[1]).await?;
    // A withdrawal, say, asks for a new mix.
    db::table("meeting_recordings")
        .update(values! { needs_mix: true })
        .await?;

    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["stored", "lost"]);
    events.assert_dispatched_where::<TrackLost>(|lost| lost.attendee == attending(&kept.scene.grace));
    let still: Vec<Option<String>> = db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("sealed_file")
        .await?;
    assert_eq!(still[1].as_deref(), Some(sealed[1].as_str()), "its file and key stay");
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    let listed = send(
        &app,
        "GET",
        &format!("/meetings/{}/recordings", kept.scene.id),
        Some(&kept.scene.ada),
        None,
    )
    .await;
    assert_eq!(listed.json()[0]["state"], "ready");
    assert_eq!(listed.json()[0]["missing_parts"], true);

    // Nothing reads it again, and nothing deletes it before its recording goes.
    let runs = kept.mixer.ran().len();
    app.travel(2.hours());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(kept.mixer.ran().len(), runs);
    assert!(kept.kept_files().await?.contains(&sealed[1]));
    app.travel(30.days());
    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(kept.kept_files().await?, Vec::<String>::new());
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn recordings_are_deleted_when_their_time_is_up(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    // A run crashed after it kept Ada's track, before it deleted her plain file.
    storage::disk(INBOX)?
        .put(&file_of("stored").await?, "sound of ada;")
        .await?;

    app.travel(29.days());
    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(count("meeting_recordings").await?, 1);
    app.travel(2.days());
    app.job(PruneRecordings::default()).await.assert_succeeded();

    assert_eq!(count("meeting_recordings").await?, 0);
    assert_eq!(count("meeting_recording_tracks").await?, 0);
    assert_eq!(kept.kept_files().await?, Vec::<String>::new());
    assert_eq!(files(INBOX).await?, Vec::<String>::new());
    drop(kept.inbox);
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn the_list_shows_each_one_what_they_may_hear(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let list = |user: &User| {
        let path = format!("/meetings/{}/recordings", kept.scene.id);
        let user = user.clone();
        let app = &app;
        async move { send(app, "GET", &path, Some(&user), None).await }
    };

    let hosted = list(&kept.scene.ada).await;
    hosted.assert_ok();
    let recording = &hosted.json()[0];
    assert_eq!(recording["id"], kept.recording.get());
    assert_eq!(recording["state"], "ready");
    assert_eq!(recording["can_manage"], true);
    assert_eq!(recording["missing_parts"], false);
    let ended: laravel::time::Timestamp = recording["ended_at"].as_str().unwrap().parse()?;
    let deleted: laravel::time::Timestamp = recording["deleted_at"].as_str().unwrap().parse()?;
    assert_eq!((deleted - ended).as_hours(), 30 * 24);

    assert_eq!(list(&kept.scene.grace).await.json()[0]["can_manage"], false);
    assert_eq!(list(&kept.scene.alan).await.json(), json!([]));
    list(&User::recorder("Sam").await?).await.assert_not_found();
    drop(kept.store);
    Ok(())
}

// An application that keeps recordings on a disk it hasn't configured doesn't start, rather than failing the first
// recording.
#[laravel::test]
async fn recordings_kept_on_a_disk_that_isnt_there_stop_the_start() {
    use laravel_rust_meetings::{MeetingsServiceProvider, RecordingStore};

    let error = crate::web::configure_meetings(
        MeetingsServiceProvider::on(crate::web::FakeMedia { records: true })
            .keeping_recordings(RecordingStore::new("nowhere", STORE)),
    )
    .create()
    .boot()
    .await
    .expect_err("booting should fail")
    .to_string();

    assert!(error.contains("the disk `nowhere`, which isn't configured"), "{error}");
}

// The disks may hold other files: the daily prune deletes only what is named like a recording, however old the rest.
#[laravel::test(app = crate::web::create_app)]
async fn the_daily_prune_leaves_what_isnt_a_recording(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let others = [
        (INBOX, "notes/readme.txt"),
        (INBOX, "cover.png"),
        (INBOX, "podcast.ogg"),
        (STORE, "2024/holiday-1.partial"),
        (STORE, "avatars/ada.png"),
    ];
    for (disk, file) in others {
        storage::disk(disk)?.put(file, "not a recording").await?;
    }
    let mine = format!("{}/cover.png", kept.recording.get());
    storage::disk(STORE)?.put(&mine, "not a recording").await?;

    app.travel(2.hours());
    app.job(PruneRecordings::default()).await.assert_succeeded();

    for (disk, file) in others.into_iter().chain([(STORE, mine.as_str())]) {
        assert!(storage::disk(disk)?.exists(file).await?, "{file}");
    }
    assert_eq!(
        count("meeting_recordings").await?,
        1,
        "the recording itself is kept until its day"
    );
    drop(kept.store);
    Ok(())
}

// The disks belong to the recordings alone, as the README asks: two that share a folder stop the start.
#[laravel::test]
async fn recordings_kept_on_two_disks_in_one_folder_stop_the_start() {
    use laravel::config::filesystems::{Filesystems, LocalDisk};
    use laravel_rust_meetings::{MeetingsServiceProvider, RecordingStore};

    for (inbox, store) in [(STORE, STORE), ("twin", STORE), (INBOX, "inside"), ("whole", STORE)] {
        let error = crate::web::configure_meetings(
            MeetingsServiceProvider::on(crate::web::FakeMedia { records: true })
                .keeping_recordings(RecordingStore::new(inbox, store)),
        )
        .with_config(|config, _| {
            let filesystems = config.section_mut::<Filesystems>();
            filesystems.add_disk("twin", LocalDisk::new("storage/app/meeting-recordings"));
            filesystems.add_disk("inside", LocalDisk::new("storage/app/meeting-inbox/kept"));
            let whole = std::env::current_dir().unwrap().join("storage/app");
            filesystems.add_disk("whole", LocalDisk::new(whole));
        })
        .create()
        .boot()
        .await
        .expect_err("booting should fail")
        .to_string();

        assert!(
            error.contains(&format!("the disks `{inbox}` and `{store}` share a folder")),
            "{error}"
        );
    }
}

// The database itself refuses a stored track without its encrypted file, and a file on a track that was never stored;
// a lost one may keep the file whose seal broke.
#[laravel::test(app = crate::web::create_app)]
async fn a_track_is_stored_exactly_when_it_names_its_encrypted_file(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let id: i64 = db::table("meeting_recording_tracks").value("id").await?.unwrap();
    let track = || db::table("meeting_recording_tracks").filter(col("id").eq(id));

    let without_file =
        db::transaction(async |_| track().update(db::values! { sealed_file: None::<String> }).await).await;
    assert!(without_file.is_err(), "a stored track without its file");
    let file_but_failed = db::transaction(async |_| track().update(db::values! { state: "failed" }).await).await;
    assert!(file_but_failed.is_err(), "a failed track with a file");
    let lost_without_file = db::transaction(async |_| {
        track()
            .update(db::values! { state: "lost", sealed_file: None::<String> })
            .await
    })
    .await;
    assert!(lost_without_file.is_err(), "a lost track with a key but no file");

    assert_eq!(track().value::<String>("state").await?.unwrap(), "stored");
    assert!(track().value::<String>("sealed_file").await?.is_some());
    drop(kept.store);
    Ok(())
}

// A relative root lies under the application's base path, wherever the process started.
#[laravel::test]
async fn the_disks_are_compared_where_the_framework_opens_them() {
    use laravel::config::app::App;
    use laravel::config::filesystems::{Filesystems, LocalDisk};
    use laravel_rust_meetings::{MeetingsServiceProvider, RecordingStore};

    let base = std::env::temp_dir().join("meetings-base-path");
    for (inbox, refused) in [("apart", false), ("inside", true)] {
        let base = base.clone();
        let booted = crate::web::configure_meetings(
            MeetingsServiceProvider::on(crate::web::FakeMedia { records: true })
                .keeping_recordings(RecordingStore::new(inbox, "here")),
        )
        .with_config(move |config, _| {
            config.section_mut::<App>().base_path = base.clone();
            let filesystems = config.section_mut::<Filesystems>();
            filesystems.add_disk("apart", LocalDisk::new("recordings-inbox"));
            filesystems.add_disk("inside", LocalDisk::new("kept/inbox"));
            filesystems.add_disk("here", LocalDisk::new(base.join("kept")));
        })
        .create()
        .boot()
        .await;

        let error = booted.err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref().is_some_and(|error| error.contains("share a folder")),
            refused,
            "{inbox}: {error:?}"
        );
    }
}

/// Grace's file is done only `later` than the run that was to keep it, which left her track in `state`: the media
/// server's report has it kept.
async fn kept_once_reported(app: &Application, later: laravel::time::Span, state: &str) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let kept = Kept::leaving_out(app, &["grace"]).await?;
    app.travel(later);
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored", state]);
    storage::disk(INBOX)?
        .put(&file_of(state).await?, "sound of grace;")
        .await?;
    let stores = queue.pushed::<StoreRecordings>().len();

    kept.reports_written(app, state).await?;

    queue.assert_pushed_times::<StoreRecordings>(stores + 1);
    // The sweep may find the same file at the same moment.
    let (reported, swept) = tokio::join!(
        app.job(StoreRecordings::of(kept.scene.id)),
        app.job(StoreRecordings::of(kept.scene.id))
    );
    reported.assert_succeeded();
    swept.assert_succeeded();
    assert_eq!(states().await?, ["stored", "stored"]);
    assert_eq!(kept.kept_files().await?.len(), 3, "both tracks and one mix");
    assert_eq!(
        kept.listens(app, &kept.scene.ada).await.text(),
        "sound of ada;sound of grace;"
    );
    Ok(())
}

// The media server finishes a file moments after it is told to stop, often after the run that is to keep it.
#[laravel::test(app = crate::web::create_app)]
async fn a_file_done_after_the_stop_is_kept_as_soon_as_the_media_server_says_so(
    app: Application,
) -> laravel::Result<()> {
    kept_once_reported(&app, 1.seconds(), "ended").await
}

#[laravel::test(app = crate::web::create_app)]
async fn a_file_done_after_its_track_was_lost_is_kept_as_soon_as_the_media_server_says_so(
    app: Application,
) -> laravel::Result<()> {
    kept_once_reported(&app, 3.minutes(), "lost").await
}

#[laravel::test(app = crate::web::create_app)]
async fn a_report_of_a_file_already_kept_starts_nothing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let kept = Kept::new(&app).await?;
    let stores = queue.pushed::<StoreRecordings>().len();

    kept.reports_written(&app, "stored").await?;

    queue.assert_pushed_times::<StoreRecordings>(stores);
    Ok(())
}

async fn file_of(state: &str) -> laravel::Result<String> {
    Ok(db::table("meeting_recording_tracks")
        .filter(col("state").eq(state))
        .value::<String>("file")
        .await?
        .unwrap())
}

#[laravel::test(app = crate::web::create_app)]
async fn a_file_that_comes_after_its_track_was_lost_is_kept_after_all(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let kept = Kept::leaving_out(&app, &["grace"]).await?;
    app.travel(3.minutes());
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored", "lost"]);

    let late = file_of("lost").await?;
    storage::disk(INBOX)?.put(&late, "sound of grace;").await?;
    let stores = queue.pushed::<StoreRecordings>().len();
    app.job(SweepRecordings::default()).await.assert_succeeded();
    queue.assert_pushed_times::<StoreRecordings>(stores + 1);
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["stored", "stored"]);
    assert_eq!(files(INBOX).await?, Vec::<String>::new(), "kept encrypted, not plain");
    assert_eq!(
        kept.listens(&app, &kept.scene.ada).await.text(),
        "sound of ada;sound of grace;"
    );

    withdraw_consent(kept.scene.id, attending(&kept.scene.grace), ConsentKind::Recording).await?;
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored"]);
    assert_eq!(kept.kept_files().await?.len(), 2, "Ada's track and the mix of it");
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn what_no_row_keeps_any_more_goes_with_the_daily_prune(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = Kept::leaving_out(&app, &["grace"]).await?;
    app.travel(3.minutes());
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    let (kept_plain, late) = (file_of("stored").await?, file_of("lost").await?);
    storage::disk(INBOX)?.put(&late, "sound of grace;").await?;
    withdraw_consent(kept.scene.id, attending(&kept.scene.grace), ConsentKind::Recording).await?;
    app.job(StoreRecordings::of(kept.scene.id)).await.assert_succeeded();
    assert_eq!(states().await?, ["stored"]);
    assert_eq!(
        files(INBOX).await?,
        Vec::<String>::new(),
        "a withdrawal deletes what came, whatever the track's state"
    );

    // The file of the withdrawn track arrives once more, a run crashed after it kept Ada's before it deleted her plain
    // one, and others left an encrypted file half written and one of a recording that is gone.
    storage::disk(INBOX)?.put(&late, "sound of grace;").await?;
    storage::disk(INBOX)?.put(&kept_plain, "sound of ada;").await?;
    let half = format!("{}/{}-{}.partial", kept.recording.get(), "a".repeat(40), "b".repeat(16));
    let gone = format!("999999/mix-{}.sealed", "c".repeat(32));
    storage::disk(STORE)?.put(&half, "half").await?;
    storage::disk(STORE)?.put(&gone, "gone").await?;
    let kept_before = kept.kept_files().await?;

    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(
        files(INBOX).await?.len(),
        2,
        "a run may still be at work on what is younger than an hour"
    );

    app.travel(2.hours());
    app.job(PruneRecordings::default()).await.assert_succeeded();
    assert_eq!(files(INBOX).await?, Vec::<String>::new());
    let mut left = kept_before;
    left.retain(|file| *file != half && *file != gone);
    assert_eq!(kept.kept_files().await?, left);
    assert!(!storage::disk(STORE)?.directory_exists("999999").await?);
    assert_eq!(kept.listens(&app, &kept.scene.ada).await.text(), "sound of ada;");
    Ok(())
}

#[laravel::test(app = crate::web::create_app)]
async fn two_runs_at_once_keep_every_track_readable(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (inbox, store) = fake_disks();
    let mixer = fake_mixer();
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
    scene.consents(ada).await?;
    scene.consents(grace).await?;
    scene.starts(&app).await?;
    for (whose, file) in in_room(&room, |room| room.files.clone()).into_iter().enumerate() {
        // Big enough that both runs encrypt at the same time.
        storage::disk(INBOX)?
            .put(&file, ["ada", "grace"][whose].repeat(1_000_000))
            .await?;
    }
    stop_recording(scene.id, &scene.ada).await?;
    scene.sync(&app).await;

    let (first, second) = tokio::join!(
        app.job(StoreRecordings::of(scene.id)),
        app.job(StoreRecordings::of(scene.id))
    );
    first.assert_succeeded();
    second.assert_succeeded();

    assert_eq!(states().await?, ["stored", "stored"]);
    let sealed: Vec<String> = db::table("meeting_recording_tracks").pluck("sealed_file").await?;
    let mix: String = db::table("meeting_recordings").value("mix_file").await?.unwrap();
    let mut kept = sealed;
    kept.push(mix);
    kept.sort();
    assert_eq!(files(STORE).await?, kept, "each run deleted its own file, if it lost");
    assert_eq!(files(INBOX).await?, Vec::<String>::new());
    let recording: i64 = db::table("meeting_recordings").value("id").await?.unwrap();
    let heard = app
        .get(format!("/meetings/{}/recordings/{recording}/audio", scene.id))
        .acting_as(&scene.ada)
        .await;
    heard.assert_ok();
    assert_eq!(heard.text().len(), 8_000_000);
    drop((inbox, store, mixer));
    Ok(())
}
