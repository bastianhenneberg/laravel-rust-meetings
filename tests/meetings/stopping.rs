//! What stops a recording and what must not keep it from stopping: a notice that can't be written, an answer that got
//! lost, a host who starts again at once, a report that comes late.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, Capture, CaptureId, ConsentKind, GuestName, MeetingAccount, Microphone, NewMeeting, Records,
    SyncRecording, TrackId, admit, arrive, give_consent, join, remove, schedule, start_recording, stop_recording,
    turn_away, withdraw_consent,
};

use crate::common::room_of;
use crate::scene::{Scene, attending, states, withdrawn_tracks};
use crate::web::{self, User, in_room, report};

/// The scene while Grace, who consented, is recorded.
async fn grace_recorded(app: &Application) -> laravel::Result<(Scene, Attendee)> {
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    scene.starts(app).await?;
    assert_eq!(scene.recorded(), ["grace"]);
    Ok((scene, grace))
}

const NOBODY: [&str; 0] = [];

#[laravel::test(app = web::create_app)]
async fn a_withdrawal_stops_the_track_though_the_notice_fails(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;
    in_room(&scene.room, |room| room.refuses = Some("announce"));

    scene.withdraws(grace).await?;
    // The job fails, so that the notice is tried again.
    app.job(SyncRecording::of(scene.id)).await.assert_failed();

    assert_eq!(scene.recorded(), NOBODY);
    assert_eq!(states().await?, ["ended"]);
    in_room(&scene.room, |room| room.refuses = None);
    scene.sync(&app).await;
    assert_eq!(scene.shown(), Some(Vec::new()));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_host_stops_the_recording_though_the_notice_fails(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    in_room(&scene.room, |room| room.refuses = Some("announce"));

    stop_recording(scene.id, &scene.ada).await?;
    app.job(SyncRecording::of(scene.id)).await.assert_failed();

    assert_eq!(scene.recorded(), NOBODY);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_lost_answer_keeps_the_file_it_may_have_written(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    in_room(&scene.room, |room| room.loses_answer = true);
    // No failed run: what the lost request started is found by its track and kept, one file and one row.
    scene.sync(&app).await;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), ["grace"]);
    let tracks = || db::table("meeting_recording_tracks").order_by("id");
    let files: Vec<String> = tracks().pluck("file").await?;
    assert_eq!(files, in_room(&scene.room, |room| room.files.clone()));
    assert_eq!(states().await?, ["recording"]);
    // The row names the capture that wrote its file, so a report that comes late is of the right one.
    let captures: Vec<String> = tracks().pluck("capture_id").await?;
    assert_eq!(captures, [format!("EG_{}_1", scene.room)]);
    let late = format!("broken {} {} grace-{}", scene.room, captures[0], scene.room);
    report(&app, &late).await.assert_no_content();
    assert_eq!(states().await?, ["failed"]);

    scene.withdraws(grace).await?;
    assert_eq!(withdrawn_tracks().await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn every_microphone_of_one_person_stops_with_their_withdrawal(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;
    scene.microphone(grace, "phone");
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["grace", "phone"]);

    scene.withdraws(grace).await?;
    scene.sync(&app).await;
    scene.microphone(grace, "reconnected");
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), NOBODY);
    assert_eq!((states().await?.len(), withdrawn_tracks().await?), (2, 2));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_consent_counts_for_one_attendee_in_one_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let other = Scene::new().await?;
    let scene = Scene::new().await?;
    let guest = arrive(scene.id, GuestName::parse("Grace")?, &[]).await?.id;
    admit(scene.id, &scene.ada, guest).await?;
    scene.consents(attending(&scene.grace)).await?;
    other.consents(attending(&other.ada)).await?;
    // Grace once more as a guest, Ada without an answer, and someone who consented in another meeting.
    scene.microphone(Attendee::Guest(guest), "guest");
    scene.microphone(attending(&scene.ada), "ada");
    scene.microphone(attending(&other.ada), "stranger");

    scene.starts(&app).await?;

    assert_eq!(scene.recorded(), NOBODY);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_consent_to_a_transcript_is_none_to_a_recording(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    give_consent(scene.id, grace, ConsentKind::Transcript).await?;

    scene.starts(&app).await?;

    assert_eq!(scene.recorded(), NOBODY);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recording_started_anew_records_nobody_who_withdrew_before(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;

    stop_recording(scene.id, &scene.ada).await?;
    scene.withdraws(grace).await?;
    scene.starts(&app).await?;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), NOBODY);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recording_started_anew_at_once_has_tracks_of_its_own(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    scene.consents(ada).await?;

    // Before any worker followed the stop.
    let first = stop_recording(scene.id, &scene.ada).await;
    let second = start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;

    first?;
    assert_eq!(scene.recorded(), ["grace", "ada"]);
    assert_eq!(states().await?, ["ended", "recording", "recording"]);
    let open: Vec<i64> = db::table("meeting_recording_tracks")
        .filter(col("ended_at").is_null())
        .pluck("recording_id")
        .await?;
    assert_eq!(open, [second.id.get(); 2]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_request_of_the_recording_before_holds_up_only_its_own_track(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    // As if the worker had died while it asked, before the host stopped and started anew.
    in_room(&scene.room, |room| room.captures.clear());
    db::table("meeting_recording_tracks")
        .update(values! { state: "starting", capture_id: None::<String>, started_at: None::<Timestamp> })
        .await?;
    stop_recording(scene.id, &scene.ada).await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    scene.consents(ada).await?;

    scene.starts(&app).await?;
    assert_eq!(scene.recorded(), ["ada"]);

    app.travel(2.minutes());
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["ada", "grace"]);
    assert_eq!(states().await?, ["failed", "recording", "recording"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_late_report_that_a_withdrawn_track_runs_is_followed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;
    let capture = in_room(&scene.room, |room| room.captures[0].clone());
    let active = format!(
        "active {} {} {}",
        scene.room,
        capture.id.as_str(),
        capture.track.as_str()
    );
    db::table("meeting_recording_tracks")
        .update(values! { state: "starting", capture_id: None::<String>, started_at: None::<Timestamp> })
        .await?;
    scene.withdraws(grace).await?;
    let synced = || queue.pushed::<SyncRecording>().len();
    let before = synced();

    report(&app, &active).await.assert_no_content();
    assert_eq!(synced(), before + 1);

    // The same of one that counts as over.
    in_room(&scene.room, |room| room.captures.clear());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["ended"]);
    let before = synced();
    report(&app, &active).await.assert_no_content();
    assert_eq!(synced(), before + 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_second_withdrawal_keeps_the_time_of_the_first(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;
    let first = || {
        db::table("meeting_recording_tracks")
            .order_by("id")
            .value::<Timestamp>("withdrawn_at")
    };
    scene.withdraws(grace).await?;
    scene.sync(&app).await;
    let before = first().await?;
    assert!(before.is_some());

    app.travel(10.minutes());
    scene.consents(grace).await?;
    scene.sync(&app).await;
    scene.withdraws(grace).await?;

    assert_eq!(first().await?, before);
    assert_eq!(withdrawn_tracks().await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_consent_given_anew_at_once_records_on_a_new_track(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;

    scene.withdraws(grace).await?;
    scene.consents(grace).await?;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), ["grace"]);
    let open = db::table("meeting_recording_tracks").filter(col("ended_at").is_null());
    assert_eq!(open.clone().count().await?, 1);
    assert_eq!(open.filter(col("withdrawn_at").is_not_null()).count().await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn of_two_captures_of_a_track_the_known_one_stays(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    in_room(&scene.room, |room| {
        let twin = Capture {
            id: CaptureId::new(format!("EG_{}_twin", scene.room)),
            track: room.captures[0].track.clone(),
        };
        room.captures.insert(0, twin);
    });

    scene.sync(&app).await;

    let left: Vec<String> = in_room(&scene.room, |room| {
        room.captures
            .iter()
            .map(|capture| capture.id.as_str().to_owned())
            .collect()
    });
    assert_eq!(left, [format!("EG_{}_1", scene.room)]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn one_run_starts_ten_tracks_and_leaves_the_rest_to_the_next(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    for n in 0..11 {
        scene.microphone(grace, &format!("microphone{n}"));
    }
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    let before = queue.pushed::<SyncRecording>().len();

    scene.sync(&app).await;
    assert_eq!(scene.recorded().len(), 10);
    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);

    scene.sync(&app).await;
    assert_eq!(scene.recorded().len(), 11);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn taking_out_and_turning_away_are_followed_at_once(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let guest = arrive(scene.id, GuestName::parse("Charles")?, &[]).await?.id;
    admit(scene.id, &scene.ada, guest).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    let synced = || queue.pushed::<SyncRecording>().len();
    let before = synced();

    remove(scene.id, &scene.ada, scene.grace.member()).await?;
    assert_eq!(synced(), before + 1);
    turn_away(scene.id, &scene.ada, guest).await?;
    assert_eq!(synced(), before + 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_that_cant_be_stopped_leaves_no_other_running_and_is_tried_again(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, grace) = grace_recorded(&app).await?;
    scene.microphone(grace, "phone");
    scene.sync(&app).await;
    let first = in_room(&scene.room, |room| {
        room.keeps = Some(room.captures[0].id.clone());
        room.captures[0].id.clone()
    });

    scene.withdraws(grace).await?;
    let alan = attending(&scene.alan);
    scene.microphone(alan, "alan");
    scene.consents(alan).await?;
    app.job(SyncRecording::of(scene.id)).await.assert_failed();

    // Nobody else is recorded before everyone is stopped who withdrew.
    assert_eq!(scene.recorded(), ["grace"]);
    assert_eq!(states().await?, ["recording", "ended"]);
    in_room(&scene.room, |room| {
        assert_eq!(room.captures[0].id, first);
        room.keeps = None;
    });
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["alan"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_that_waits_for_its_answer_takes_no_other_tracks_recording(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    // The first one's end was reported though the media server still lists it, and another run asked anew.
    let tracks = || db::table("meeting_recording_tracks");
    let track: String = tracks().value("media_track_id").await?.unwrap();
    let recording_id: i64 = tracks().value("recording_id").await?.unwrap();
    let consent_id: i64 = tracks().value("consent_id").await?.unwrap();
    let now = Timestamp::now();
    tracks()
        .update(values! { state: "ended", open_track_id: None::<String>, ended_at: now })
        .await?;
    tracks()
        .insert(values! {
            recording_id: recording_id,
            consent_id: consent_id,
            state: "starting",
            media_track_id: track.as_str(),
            open_track_id: track.as_str(),
            file: "another.ogg",
            created_at: now,
        })
        .await?;

    scene.sync(&app).await;

    assert_eq!(scene.recorded(), NOBODY);
    assert_eq!(states().await?, ["ended", "starting"]);
    Ok(())
}

#[laravel::test(app = web::create_app_that_cant_record)]
async fn what_runs_is_stopped_though_recording_isnt_set_up_any_more(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let review = NewMeeting::titled(Title::parse("Review")?);
    let id = schedule(ada.member(), review).await?.id;
    // Scheduled while recording was set up.
    db::table("meetings")
        .filter(col("id").eq(id))
        .update(values! { allows_recording: true })
        .await?;
    join(id, &ada).await?;
    let room = room_of(id).await?;
    give_consent(id, attending(&ada), ConsentKind::Recording).await?;
    let consent_id: i64 = db::table("meeting_consents").value("id").await?.unwrap();
    let now = Timestamp::now();
    let recording_id = db::table("meeting_recordings")
        .insert_get_id(
            values! {
                meeting_id: id,
                state: "running",
                running_key: id,
                started_by_kind: "person",
                started_by_id: ada.id,
                started_at: now,
            },
            "id",
        )
        .await?;
    let capture = Capture {
        id: CaptureId::new(format!("EG_{room}_1")),
        track: TrackId::new(format!("TR_{room}")),
    };
    db::table("meeting_recording_tracks")
        .insert(values! {
            recording_id: recording_id,
            consent_id: consent_id,
            state: "recording",
            media_track_id: capture.track.as_str(),
            open_track_id: capture.track.as_str(),
            capture_id: capture.id.as_str(),
            file: "kept.ogg",
            created_at: now,
            started_at: now,
        })
        .await?;
    in_room(&room, |room| {
        let another = TrackId::new("TR_another");
        room.captures.push(capture);
        room.microphones.push(Microphone {
            attendee: attending(&ada),
            track: another,
        });
    });
    let sync = async || {
        app.job(SyncRecording::of(id)).await.assert_succeeded();
    };
    let running = || in_room(&room, |room| (room.captures.len(), room.notice.recording.is_some()));

    // Nothing new starts, and what may run goes on.
    sync().await;
    assert_eq!(running(), (1, true));

    // A stop that fails fails the run, which is tried again, until the media server lets go of it.
    in_room(&room, |room| room.keeps = Some(room.captures[0].id.clone()));
    withdraw_consent(id, attending(&ada), ConsentKind::Recording).await?;
    app.job(SyncRecording::of(id)).await.assert_failed();
    assert_eq!(running(), (1, true));
    assert_eq!(states().await?, ["recording"]);
    in_room(&room, |room| room.keeps = None);
    sync().await;
    assert_eq!(running(), (0, true));
    assert_eq!(states().await?, ["ended"]);

    // A host needs no right to record to stop it, and the room hears of it.
    stop_recording(id, &ada).await?;
    sync().await;
    assert_eq!(running(), (0, false));
    Ok(())
}

// Before the recording service restarts, every track is stopped and its file finished, and no new one starts for two
// minutes: the room says that the recording is interrupted, and afterwards it goes on in a new track.
#[laravel::test(app = web::create_app)]
async fn draining_stops_every_track_and_holds_off_new_ones_for_a_restart(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;

    app.command("meetings:recordings-drain")
        .await
        .assert_successful()
        .assert_error_output_contains("Every track stopped in 1 meetings");
    assert_eq!(scene.recorded(), Vec::<String>::new());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["ended", "waiting"]);
    assert!(scene.interrupted());

    app.travel(3.minutes());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["ended", "recording"]);
    assert_eq!(scene.recorded(), ["grace"]);
    assert!(!scene.interrupted());
    Ok(())
}

// A track the media server doesn't let go of within the wait fails the command, which names it.
#[laravel::test(app = web::create_app)]
async fn draining_fails_while_the_media_server_records_on(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (scene, _) = grace_recorded(&app).await?;
    let capture = in_room(&scene.room, |room| {
        room.keeps = Some(room.captures[0].id.clone());
        room.captures[0].id.clone()
    });

    app.command("meetings:recordings-drain --wait 0")
        .await
        .assert_failed()
        .assert_error_output_contains(capture.as_str());
    assert_eq!(scene.recorded(), ["grace"]);
    Ok(())
}

/// Grace is recorded, the worker died before it kept the media server's answer, and `after` that the recording stops.
/// What records her.
async fn stopped_unanswered(app: &Application, scene: &Scene, after: laravel::time::Span) -> laravel::Result<Capture> {
    app.freeze_time();
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(app).await;
    db::table("meeting_recording_tracks")
        .filter(col("open_track_id").is_not_null())
        .update(values! { state: "starting", capture_id: None::<String>, started_at: None::<Timestamp> })
        .await?;
    app.travel(after);
    stop_recording(scene.id, &scene.ada).await?;
    Ok(in_room(&scene.room, |room| room.captures[0].clone()))
}

async fn broken_off(app: &Application, scene: &Scene, capture: &Capture) {
    let (id, track) = (capture.id.as_str(), capture.track.as_str());
    report(app, &format!("broken {} {id} {track}", scene.room))
        .await
        .assert_no_content();
}

/// Nobody knew for three minutes that it was recorded: broken off after the stop, those three minutes are missing.
#[laravel::test(app = web::create_app)]
async fn a_track_whose_answer_got_lost_and_that_ran_for_minutes_is_missing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let capture = stopped_unanswered(&app, &scene, 3.minutes()).await?;
    scene.sync(&app).await;
    assert_eq!(states().await?, ["ended"]);

    broken_off(&app, &scene, &capture).await;

    assert_eq!(states().await?, ["failed"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_reported_broken_off_before_its_answer_counts_from_its_request(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let soon = Scene::new().await?;
    let capture = stopped_unanswered(&app, &soon, 200.milliseconds()).await?;
    broken_off(&app, &soon, &capture).await;
    assert_eq!(states().await?, ["empty"]);

    let late = Scene::new().await?;
    let capture = stopped_unanswered(&app, &late, 3.minutes()).await?;
    broken_off(&app, &late, &capture).await;
    assert_eq!(states().await?, ["empty", "failed"]);
    Ok(())
}
