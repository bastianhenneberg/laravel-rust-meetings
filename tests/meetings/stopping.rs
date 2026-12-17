//! What stops a recording and what must not keep it from stopping: a notice that can't be written, an answer that got
//! lost, a host who starts again at once, a report that comes late.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_meetings::{
    Attendee, Capture, CaptureId, ConsentKind, GuestName, MeetingAccount, SyncRecording, admit, arrive, give_consent,
    remove, start_recording, stop_recording, turn_away,
};

use crate::scene::{Scene, attending, states, withdrawn_tracks};
use crate::web::{self, in_room, report};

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
    start_recording(scene.id, &scene.ada).await?;
    in_room(&scene.room, |room| room.loses_answer = true);
    app.job(SyncRecording::of(scene.id)).await.assert_failed();

    // The next run finds the one nobody heard of, stops it and starts anew.
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), ["grace"]);
    let tracks = || db::table("meeting_recording_tracks").order_by("id");
    let files: Vec<String> = tracks().pluck("file").await?;
    assert_eq!(files, in_room(&scene.room, |room| room.files.clone()));
    assert_eq!(states().await?, ["ended", "recording"]);
    // Each file's row names the capture that wrote it, so a report that comes late is of the right one.
    let captures: Vec<String> = tracks().pluck("capture_id").await?;
    assert_eq!(captures, [1, 2].map(|n| format!("EG_{}_{n}", scene.room)));
    let late = format!("broken {} {} grace-{}", scene.room, captures[0], scene.room);
    report(&app, &late).await.assert_no_content();
    assert_eq!(states().await?, ["failed", "recording"]);

    scene.withdraws(grace).await?;
    assert_eq!(withdrawn_tracks().await?, 2);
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
    let second = start_recording(scene.id, &scene.ada).await?;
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
    start_recording(scene.id, &scene.ada).await?;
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
    start_recording(scene.id, &scene.ada).await?;
    let synced = || queue.pushed::<SyncRecording>().len();
    let before = synced();

    remove(scene.id, &scene.ada, scene.grace.member()).await?;
    assert_eq!(synced(), before + 1);
    turn_away(scene.id, &scene.ada, guest).await?;
    assert_eq!(synced(), before + 2);
    Ok(())
}
