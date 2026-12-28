//! Recording a meeting: who may start and stop it, that nobody is recorded without their own consent, and that what
//! the media server records follows the database, whatever it reports, refuses or forgets.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    Attendee, CONVERSATION_NOT_RECORDED, Capture, ConsentAnswer, ConsentChanged, ConsentKind, ForgetMember, GuestName,
    MEETING_NOT_STARTED, MeetingAccount, MeetingId, NewMeeting, RECORDING_NOT_ALLOWED, RECORDING_NOT_SET_UP,
    RecordingEnded, RecordingResumed, RecordingStarted, RecordingState, RecordingUnavailable, Records, StoreRecordings,
    SweepRecordings, SyncRecording, TrackRecordingEnded, TrackRecordingStarted, admit, arrive, end, give_consent, join,
    meeting, remove, schedule, start_huddle, start_recording, stop_recording, turn_away, withdraw_consent,
};
use serde_json::{Value, json};

use crate::common::{count, group_of, room_of};
use crate::scene::{Scene, attending, states, withdrawn_tracks};
use crate::web::{self, User, asked_about, in_room, report, send};

#[laravel::test(app = web::create_app)]
async fn only_who_consents_is_recorded_and_the_room_shows_it_first(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let (ada, grace, alan) = (attending(&scene.ada), attending(&scene.grace), attending(&scene.alan));
    for (attendee, track) in [(ada, "ada"), (grace, "grace"), (alan, "alan")] {
        scene.microphone(attendee, track);
    }
    scene.consents(ada).await?;
    withdraw_consent(scene.id, alan, ConsentKind::Recording).await?;

    let recording = start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;

    // Grace hasn't answered and Alan declined: neither is recorded.
    assert_eq!(recording.state, RecordingState::Running);
    assert_eq!(scene.recorded(), ["ada"]);
    assert_eq!(scene.shown(), Some(vec![ada]));
    assert_eq!(scene.steps(), ["announce", "record", "announce"]);

    scene.consents(grace).await?;
    scene.sync(&app).await;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), ["ada", "grace"]);
    assert_eq!(scene.shown(), Some(vec![ada, grace]));
    assert_eq!(states().await?, ["recording", "recording"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_notice_that_cant_be_shown_records_nobody(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    scene.microphone(attending(&scene.ada), "ada");
    scene.consents(attending(&scene.ada)).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    in_room(&scene.room, |room| room.refuses = Some("announce"));

    app.job(SyncRecording::of(scene.id)).await.assert_failed();

    assert_eq!(scene.recorded(), [] as [&str; 0]);
    assert_eq!(count("meeting_recording_tracks").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn withdrawing_stops_ones_own_track_and_marks_all_that_was_recorded(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let (ada, grace) = (attending(&scene.ada), attending(&scene.grace));
    scene.microphone(ada, "ada");
    scene.microphone(grace, "grace");
    scene.consents(ada).await?;
    scene.consents(grace).await?;
    // A first recording, over before the one that runs when Grace withdraws.
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    stop_recording(scene.id, &scene.ada).await?;
    scene.sync(&app).await;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["ada", "grace"]);
    let before = queue.pushed::<SyncRecording>().len();

    withdraw_consent(scene.id, grace, ConsentKind::Recording).await?;
    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), ["ada"]);
    assert_eq!(scene.shown(), Some(vec![ada]));
    assert_eq!(states().await?, ["ended", "ended", "recording", "ended"]);
    assert_eq!(withdrawn_tracks().await?, 2);
    // The consent keeps its row, and every track the one it was recorded with.
    let kept: Option<Timestamp> = db::table("meeting_consents")
        .filter(col("attendee_id").eq(scene.grace.id))
        .value("given_at")
        .await?;
    assert!(kept.is_some());

    // Consenting again records anew; what was withdrawn stays withdrawn.
    scene.consents(grace).await?;
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["ada", "grace"]);
    assert_eq!(withdrawn_tracks().await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_consent_withdrawn_while_its_track_starts_stops_it_at_once(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    in_room(&scene.room, |room| room.withdraws = Some((scene.id, grace)));

    scene.sync(&app).await;

    assert_eq!(scene.steps(), ["announce", "record", "stop", "announce"]);
    assert_eq!(scene.recorded(), [] as [&str; 0]);
    assert_eq!(scene.shown(), Some(Vec::new()));
    assert_eq!(states().await?, ["ended"]);
    assert_eq!(withdrawn_tracks().await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn taking_someone_out_or_turning_a_guest_away_stops_their_track(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    let charles = arrive(scene.id, GuestName::parse("Charles")?, &[ConsentKind::Recording])
        .await?
        .id;
    let dora = arrive(scene.id, GuestName::parse("Dora")?, &[ConsentKind::Recording])
        .await?
        .id;
    admit(scene.id, &scene.ada, charles).await?;
    scene.microphone(grace, "grace");
    scene.microphone(Attendee::Guest(charles), "charles");
    // Dora still waits, and a microphone of hers would be one that came in with a stolen token.
    scene.microphone(Attendee::Guest(dora), "dora");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["grace", "charles"]);

    remove(scene.id, &scene.ada, scene.grace.member()).await?;
    turn_away(scene.id, &scene.ada, charles).await?;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), [] as [&str; 0]);
    // Who was taken out withdraws all the same.
    withdraw_consent(scene.id, grace, ConsentKind::Recording).await?;
    withdraw_consent(scene.id, Attendee::Guest(charles), ConsentKind::Recording).await?;
    assert_eq!(withdrawn_tracks().await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn stopping_and_the_end_of_the_meeting_stop_every_track(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    scene.microphone(attending(&scene.ada), "ada");
    scene.consents(attending(&scene.ada)).await?;

    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    let again = start_recording(scene.id, &scene.ada, Records::Sound).await.unwrap_err();
    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(again.to_string(), "A recording is already running, started by Ada.");
    scene.sync(&app).await;
    stop_recording(scene.id, &scene.ada).await?;
    stop_recording(scene.id, &scene.ada).await?;
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), [] as [&str; 0]);
    assert_eq!(scene.shown(), None);
    events.assert_dispatched_times::<RecordingStarted>(1);
    events.assert_dispatched_times::<RecordingEnded>(1);

    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    end(scene.id, &scene.ada).await?;
    scene.sync(&app).await;

    assert_eq!(scene.recorded(), [] as [&str; 0]);
    assert_eq!(scene.shown(), None);
    events.assert_dispatched_times::<RecordingEnded>(2);
    events.assert_dispatched_times::<TrackRecordingStarted>(2);
    events.assert_dispatched_times::<TrackRecordingEnded>(2);
    let ended = meeting(scene.id, &scene.ada).await?.recording.unwrap();
    assert_eq!(ended.state, RecordingState::Ended);
    assert!(ended.ended_at.is_some());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_room_that_empties_ends_the_recording_and_not_the_meeting(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;

    report(&app, &format!("finished {}", scene.room))
        .await
        .assert_no_content();

    let present = meeting(scene.id, &scene.ada).await?;
    assert_eq!(present.recording.unwrap().state, RecordingState::Ended);
    assert!(!present.meeting.has_ended());
    events.assert_dispatched_where::<RecordingEnded>(|ended| ended.by.is_none());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_microphone_or_someone_joining_is_followed_only_while_recorded(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let on = format!("microphone {}", scene.room);
    let joined = format!("joined {} p:{}", scene.room, scene.grace.id);

    report(&app, &on).await.assert_no_content();
    report(&app, "microphone nowhere").await.assert_no_content();
    queue.assert_not_pushed::<SyncRecording>();

    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    report(&app, &on).await.assert_no_content();
    report(&app, &joined).await.assert_no_content();
    queue.assert_pushed_times::<SyncRecording>(3);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_report_is_kept_once_and_before_the_answer_too(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    let capture = in_room(&scene.room, |room| room.captures.remove(0));
    let line = |what: &str| {
        format!(
            "{what} {} {} {}",
            scene.room,
            capture.id.as_str(),
            capture.track.as_str()
        )
    };

    // As if the worker had died before it kept the answer.
    db::table("meeting_recording_tracks")
        .update(values! { state: "starting", capture_id: None::<String>, started_at: None::<Timestamp> })
        .await?;
    for report_line in [line("active"), line("active")] {
        report(&app, &report_line).await.assert_no_content();
    }
    assert_eq!(states().await?, ["recording"]);
    // Long enough for the media server to have written some of it.
    app.travel(2.seconds());
    for report_line in [line("over"), line("over"), line("active")] {
        report(&app, &report_line).await.assert_no_content();
    }

    assert_eq!(states().await?, ["ended"]);
    events.assert_dispatched_times::<TrackRecordingEnded>(1);
    // A file that breaks off after its track was stopped isn't complete.
    report(&app, &line("broken")).await.assert_no_content();
    assert_eq!(states().await?, ["failed"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_whose_end_was_never_reported_is_closed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;

    // Grace left: the media server stopped, and its report got lost.
    in_room(&scene.room, |room| {
        room.captures.clear();
        room.microphones.clear();
    });
    scene.sync(&app).await;

    assert_eq!(states().await?, ["ended"]);
    assert_eq!(scene.shown(), Some(Vec::new()));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_request_whose_worker_died_is_taken_for_lost_and_asked_again(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    in_room(&scene.room, |room| room.captures.clear());
    db::table("meeting_recording_tracks")
        .update(values! { state: "starting", capture_id: None::<String> })
        .await?;

    // Another run may still be waiting for its answer.
    scene.sync(&app).await;
    assert_eq!(states().await?, ["starting"]);
    app.travel(2.minutes());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["waiting"]);
    app.travel(1.minutes());
    scene.sync(&app).await;

    // The same row and the same file: what the lost request may have written stays one track.
    assert_eq!(states().await?, ["recording"]);
    assert_eq!(scene.recorded(), ["grace"]);
    assert_eq!(
        in_room(&scene.room, |room| room.files.clone())
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        1
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_sweep_looks_after_every_open_track_and_gives_up_after_a_day(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    stop_recording(scene.id, &scene.ada).await?;
    in_room(&scene.room, |room| room.refuses = Some("captures"));
    app.job(SyncRecording::of(scene.id)).await.assert_failed();
    let before = queue.pushed::<SyncRecording>().len();

    app.job(SweepRecordings::default()).await.assert_succeeded();
    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);
    assert_eq!(states().await?, ["recording"]);

    app.travel(25.hours());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    assert_eq!(states().await?, ["failed"]);

    app.job(SweepRecordings::default()).await.assert_succeeded();
    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn what_nobody_asked_for_is_stopped(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;
    // A second recording of the same track, such as of a request that was answered after it was given up.
    in_room(&scene.room, |room| {
        let mut twin = room.captures[0].clone();
        twin.id = laravel_rust_meetings::CaptureId::new(format!("EG_{}_twin", scene.room));
        room.captures.push(twin);
    });

    scene.sync(&app).await;

    let left = in_room(&scene.room, |room| room.captures.clone());
    assert_eq!(left.len(), 1);
    assert!(left[0].id.as_str().ends_with("_1"));
    assert_eq!(states().await?, ["recording"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_media_server_that_refuses_holds_up_nothing_and_is_asked_again_when_due(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let (ada, grace) = (attending(&scene.ada), attending(&scene.grace));
    scene.microphone(ada, "ada");
    scene.microphone(grace, "grace");
    scene.consents(ada).await?;
    scene.consents(grace).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    in_room(&scene.room, |room| room.refuses = Some("record"));

    // No failed job, and one row per track however often it is asked: each track waits on its own.
    for _ in 0..3 {
        scene.sync(&app).await;
    }
    assert_eq!(states().await?, ["waiting", "waiting"]);
    assert_eq!(in_room(&scene.room, |room| room.requests), 2);
    assert!(scene.interrupted());
    broadcasts.assert_broadcasted_where::<RecordingUnavailable>(|told| told.channels.len() == 1);
    broadcasts.assert_broadcasted_times::<RecordingUnavailable>(1);

    // Back, it is asked only when the track is due, under the same name.
    in_room(&scene.room, |room| room.refuses = None);
    scene.sync(&app).await;
    assert_eq!(states().await?, ["waiting", "waiting"]);
    app.travel(61.seconds());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["recording", "recording"]);
    assert!(!scene.interrupted());
    broadcasts.assert_broadcasted_times::<RecordingResumed>(1);
    assert_eq!(in_room(&scene.room, |room| room.files.len()), 2);

    // One that breaks off is told to the hosts, and left alone for a while.
    let capture = in_room(&scene.room, |room| room.captures.remove(0));
    let broken = format!(
        "broken {} {} {}",
        scene.room,
        capture.id.as_str(),
        capture.track.as_str()
    );
    report(&app, &broken).await.assert_no_content();
    broadcasts.assert_broadcasted_times::<RecordingUnavailable>(2);
    scene.sync(&app).await;
    assert_eq!(states().await?, ["failed", "recording"]);
    app.travel(6.minutes());
    scene.sync(&app).await;
    assert_eq!(states().await?, ["failed", "recording", "recording"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn tracks_wait_longer_the_more_often_they_were_refused(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    scene.consents(ada).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    in_room(&scene.room, |room| room.refuses = Some("record"));

    let mut asked = Vec::new();
    for minutes in [1, 2, 5, 15, 15] {
        scene.sync(&app).await;
        app.travel((minutes * 60 - 1).seconds());
        scene.sync(&app).await;
        asked.push(in_room(&scene.room, |room| room.requests));
        app.travel(1.seconds());
    }
    assert_eq!(asked, [1, 2, 3, 4, 5]);
    assert_eq!(states().await?, ["waiting"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn recording_is_for_hosts_of_a_running_meeting_that_allows_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let recording_grace = User::recorder("Member").await?;
    laravel_rust_meetings::invite(scene.id, &scene.ada, &[recording_grace.member()]).await?;
    let path = |id: MeetingId| format!("/meetings/{id}/recording");
    let plain = schedule(scene.ada.member(), NewMeeting::titled(Title::parse("Plain")?))
        .await?
        .id;
    let huddle = start_huddle(group_of(&scene.ada, &[&scene.grace]).await?, scene.ada.member())
        .await?
        .meeting
        .id;
    let planned = schedule(
        scene.ada.member(),
        NewMeeting::titled(Title::parse("Planned")?).allowing_recording(),
    )
    .await?
    .id;

    for method in ["POST", "DELETE"] {
        send(&app, method, &path(scene.id), Some(&recording_grace), None)
            .await
            .assert_forbidden();
    }
    for (id, why) in [(plain, RECORDING_NOT_ALLOWED), (huddle, CONVERSATION_NOT_RECORDED)] {
        send(&app, "POST", &path(id), Some(&scene.ada), None)
            .await
            .assert_forbidden()
            .assert_json_path("message", why);
    }
    send(&app, "POST", &path(planned), Some(&scene.ada), None)
        .await
        .assert_status(409)
        .assert_json_path("message", MEETING_NOT_STARTED);
    assert_eq!(count("meeting_recordings").await?, 0);

    send(&app, "POST", &path(scene.id), Some(&scene.ada), None)
        .await
        .assert_ok()
        .assert_json_path("state", "running");
    send(&app, "DELETE", &path(scene.id), Some(&scene.ada), None)
        .await
        .assert_no_content();
    end(scene.id, &scene.ada).await?;
    send(&app, "POST", &path(scene.id), Some(&scene.ada), None)
        .await
        .assert_status(409);
    assert_eq!(count("meeting_recordings").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app_that_cant_record)]
async fn a_media_server_that_isnt_set_up_to_record_is_never_asked(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let asked = json!({ "title": "Review", "allows_recording": true });

    send(&app, "POST", "/meetings", Some(&ada), Some(asked))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.allows_recording.0", RECORDING_NOT_SET_UP);
    assert_eq!(count("meetings").await?, 0);

    // One scheduled before the recording service was taken away. Without a queue, a job that fails would fail the
    // request it runs in.
    let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]);
    let id = schedule(ada.member(), review).await?.id;
    join(id, &ada).await?;
    db::table("meetings").update(values! { allows_recording: true }).await?;
    let consent = format!("/meetings/{id}/consents/recording");
    for method in ["PUT", "DELETE"] {
        send(&app, method, &consent, Some(&grace), None)
            .await
            .assert_no_content();
    }
    app.job(SyncRecording::of(id)).await.assert_succeeded();
    let refused = start_recording(id, &ada, Records::Sound).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(refused.to_string(), RECORDING_NOT_SET_UP);
    assert_eq!(count("meeting_recordings").await?, 0);
    let room = room_of(id).await?;
    assert!(
        asked_about(&room)
            .iter()
            .all(|asked| asked.starts_with("open") || asked.starts_with("token"))
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_host_stops_a_recording_they_may_not_start(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    scene.starts(&app).await?;
    app.job(ForgetMember::new(scene.ada.member())).await.assert_succeeded();
    let recording = format!("/meetings/{}/recording", scene.id);

    // Alan takes part, and Grace hosts since Ada's account is gone.
    for (method, user) in [("DELETE", &scene.alan), ("POST", &scene.grace)] {
        send(&app, method, &recording, Some(user), None)
            .await
            .assert_forbidden();
    }
    send(&app, "DELETE", &recording, Some(&scene.grace), None)
        .await
        .assert_no_content();

    let states: Vec<String> = db::table("meeting_recordings").pluck("state").await?;
    assert_eq!(states, ["ended"]);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn allowing_recording_takes_the_right_to_record(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let body = |allows: Value| Some(json!({ "title": "Review", "allows_recording": allows }));

    send(&app, "POST", "/meetings", Some(&grace), body(json!(true)))
        .await
        .assert_forbidden();
    send(&app, "POST", "/meetings", Some(&ada), body(json!("maybe")))
        .await
        .assert_unprocessable();
    assert_eq!(count("meetings").await?, 0);

    send(&app, "POST", "/meetings", Some(&ada), body(json!(true)))
        .await
        .assert_created()
        .assert_json_path("allows_recording", true);
    send(&app, "POST", "/meetings", Some(&grace), body(json!(false)))
        .await
        .assert_created()
        .assert_json_path("allows_recording", false);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_answer_is_shown_to_whoever_gave_it_and_a_no_to_nobody_else(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let path = format!("/meetings/{}/consents/recording", scene.id);
    assert_eq!(meeting(scene.id, &scene.grace).await?.recording_answer, None);

    for _ in 0..2 {
        send(&app, "DELETE", &path, Some(&scene.grace), None)
            .await
            .assert_no_content();
    }
    assert_eq!(
        meeting(scene.id, &scene.grace).await?.recording_answer,
        Some(ConsentAnswer::Declined)
    );
    let for_ada = json!(meeting(scene.id, &scene.ada).await?);
    assert_eq!(for_ada["consents"], json!([]));
    assert_eq!(for_ada["recording_answer"], json!(null));
    broadcasts.assert_broadcasted_times::<ConsentChanged>(1);
    broadcasts.assert_broadcasted_where::<ConsentChanged>(|told| {
        told.channels.len() == 1 && told.payload["given"] == false && told.payload.get("answer").is_none()
    });

    send(&app, "PUT", &path, Some(&scene.grace), None)
        .await
        .assert_no_content();
    assert_eq!(
        meeting(scene.id, &scene.grace).await?.recording_answer,
        Some(ConsentAnswer::Given)
    );
    assert_eq!(count("meeting_consents").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_with_a_recording_cant_be_deleted_from_under_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    scene.microphone(attending(&scene.ada), "ada");
    scene.consents(attending(&scene.ada)).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    scene.sync(&app).await;

    let deleted = db::transaction(async |_| db::table("meetings").filter(col("id").eq(scene.id)).delete().await).await;

    assert_eq!(deleted.ok(), None);
    assert_eq!(count("meetings").await?, 1);
    assert_eq!(count("meeting_recording_tracks").await?, 1);
    Ok(())
}

/// The whole way on a queue worker, which in a debug build starts its jobs deep in its own frames, and the scheduler's
/// part of it.
fn create_app_with_a_queue() -> Application {
    web::configure().with_env("QUEUE_CONNECTION", "database").create()
}

#[laravel::test(app = create_app_with_a_queue)]
async fn the_worker_records_and_the_scheduler_sweeps(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let scene = Scene::new().await?;
    let assistant = Attendee::Member(Member::Person(scene.grace.id));
    scene.microphone(assistant, "grace");
    scene.consents(assistant).await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;

    app.command("queue:work --stop-when-empty").await.assert_successful();
    assert_eq!(scene.recorded(), ["grace"]);

    in_room(&scene.room, |room| room.captures.clear());
    in_room(&scene.room, |room| room.microphones.clear());
    app.travel_to(Timestamp::from_second(
        laravel::now().timestamp().as_second() / 300 * 300 + 300,
    )?);
    app.command("schedule:run").await.assert_successful();
    app.command("queue:work --stop-when-empty").await.assert_successful();
    assert_eq!(states().await?, ["ended"]);
    Ok(())
}

/// Ada consents to the sound, and a moment later to the transcript: her track of the sound alone is stopped for one of
/// both. The media server had written nothing of it yet and reports it broken off after the stop.
async fn replaced_after(app: &Application, scene: &Scene, ran: laravel::time::Span) -> laravel::Result<()> {
    app.freeze_time();
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    scene.consents(ada).await?;
    scene.sync(app).await;
    let sound = in_room(&scene.room, |room| room.captures[0].clone());
    app.travel(ran);
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    scene.sync(app).await;
    let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
    report(app, &broken).await.assert_no_content();
    Ok(())
}

/// Whether the recording of the scene is listed with a missing part, and how many parts its transcript misses.
async fn missing(app: &Application, scene: &Scene) -> laravel::Result<(Value, i32)> {
    let listed = send(
        app,
        "GET",
        &format!("/meetings/{}/recordings", scene.id),
        Some(&scene.ada),
        None,
    )
    .await;
    let transcript: Option<i32> = db::table("meeting_transcripts").value("missing_parts").await?;
    Ok((
        listed.json()[0]["missing_parts"].clone(),
        transcript.unwrap_or_default(),
    ))
}

#[laravel::test(app = web::create_app)]
async fn a_track_replaced_before_the_media_server_wrote_any_of_it_ends_empty_and_misses_nothing(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;

    replaced_after(&app, &scene, 200.milliseconds()).await?;

    assert_eq!(states().await?, ["empty", "recording"]);
    assert_eq!(missing(&app, &scene).await?, (json!(false), 0));
    assert!(!scene.interrupted());
    broadcasts.assert_not_broadcasted::<RecordingUnavailable>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_replaced_after_it_ran_a_while_and_then_broken_off_is_missing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;

    replaced_after(&app, &scene, 3.seconds()).await?;

    assert_eq!(states().await?, ["failed", "recording"]);
    assert_eq!(missing(&app, &scene).await?, (json!(true), 0));
    Ok(())
}

/// The media server breaks off a track the package never stopped, however soon: a part is missing, and the room shows
/// the recording as interrupted.
#[laravel::test(app = web::create_app)]
async fn a_track_the_media_server_breaks_off_by_itself_is_missing_however_short(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    scene.consents(ada).await?;
    scene.starts(&app).await?;
    let sound = in_room(&scene.room, |room| room.captures.remove(0));
    app.travel(200.milliseconds());

    let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
    report(&app, &broken).await.assert_no_content();

    assert_eq!(states().await?[0], "failed");
    assert_eq!(missing(&app, &scene).await?.0, json!(true));
    broadcasts.assert_broadcasted::<RecordingUnavailable>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_empty_track_is_neither_kept_nor_waited_for_and_goes_with_its_recording(
    app: Application,
) -> laravel::Result<()> {
    let _disks = web::fake_disks();
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    replaced_after(&app, &scene, 200.milliseconds()).await?;
    stop_recording(scene.id, &scene.ada).await?;
    scene.sync(&app).await;

    app.job(StoreRecordings::of(scene.id)).await.assert_succeeded();
    app.travel(10.minutes());
    app.job(SweepRecordings::default()).await.assert_succeeded();
    app.job(StoreRecordings::of(scene.id)).await.assert_succeeded();

    assert_eq!(states().await?, ["empty", "lost"]);
    let recording: i64 = db::table("meeting_recordings").value("id").await?.unwrap_or_default();
    send(
        &app,
        "DELETE",
        &format!("/meetings/{}/recordings/{recording}", scene.id),
        Some(&scene.ada),
        None,
    )
    .await
    .assert_successful();
    assert_eq!(count("meeting_recording_tracks").await?, 0);
    assert_eq!(count("meeting_recordings").await?, 0);
    Ok(())
}

/// Ada's track is replaced as in [`replaced_after`], and the media server's report that it broke off comes before the
/// package kept that it stopped it.
async fn overtaken_after(app: &Application, scene: &Scene, ran: laravel::time::Span) -> laravel::Result<()> {
    app.freeze_time();
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    scene.consents(ada).await?;
    scene.sync(app).await;
    let sound = in_room(&scene.room, |room| room.captures.remove(0));
    app.travel(ran);
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
    report(app, &broken).await.assert_no_content();
    scene.sync(app).await;
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_replaced_at_once_ends_empty_when_the_report_overtakes_its_stop(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;

    overtaken_after(&app, &scene, 200.milliseconds()).await?;

    assert_eq!(states().await?, ["empty", "recording"]);
    assert_eq!(missing(&app, &scene).await?, (json!(false), 0));
    assert!(!scene.interrupted());
    broadcasts.assert_not_broadcasted::<RecordingUnavailable>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_replaced_after_it_ran_a_while_is_missing_when_the_report_overtakes_its_stop(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;

    overtaken_after(&app, &scene, 3.seconds()).await?;

    assert_eq!(states().await?, ["failed", "recording"]);
    assert_eq!(missing(&app, &scene).await?, (json!(true), 0));
    Ok(())
}

/// Ada's track is to be replaced after 200 ms, and the media server takes three seconds to stop it. What records her.
async fn slowly_stopped(app: &Application, scene: &Scene) -> laravel::Result<Capture> {
    app.freeze_time();
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    scene.consents(ada).await?;
    scene.sync(app).await;
    let sound = in_room(&scene.room, |room| {
        room.keeps = Some(room.captures[0].id.clone());
        room.captures[0].clone()
    });
    app.travel(200.milliseconds());
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    app.job(SyncRecording::of(scene.id)).await.assert_failed();
    app.travel(3.seconds());
    in_room(&scene.room, |room| room.keeps = None);
    Ok(sound)
}

#[laravel::test(app = web::create_app)]
async fn how_long_the_media_server_takes_to_stop_a_track_doesnt_make_it_missing(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    for report_overtakes in [true, false] {
        let scene = Scene::new().await?;
        let sound = slowly_stopped(&app, &scene).await?;
        let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());

        if report_overtakes {
            in_room(&scene.room, |room| room.captures.clear());
            report(&app, &broken).await.assert_no_content();
            scene.sync(&app).await;
        } else {
            scene.sync(&app).await;
            report(&app, &broken).await.assert_no_content();
        }

        let ended: Vec<String> = db::table("meeting_recording_tracks")
            .order_by(col("id").desc())
            .limit(2)
            .pluck("state")
            .await?;
        assert_eq!(
            ended,
            ["recording", "empty"],
            "the report overtakes the stop: {report_overtakes}"
        );
    }
    Ok(())
}

/// Ada's consent to the transcript replaces her track after 200 ms, the stop fails, and she takes the transcript back:
/// the same track is wanted again and records on until the recording stops.
#[laravel::test(app = web::create_app)]
async fn a_track_wanted_again_after_its_stop_failed_counts_until_it_is_stopped_again(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let last_state = async || -> laravel::Result<Option<String>> {
        db::table("meeting_recording_tracks")
            .order_by(col("id").desc())
            .value("state")
            .await
    };
    for ran_on in [30.minutes(), 5.seconds()] {
        let scene = Scene::new().await?;
        let sound = slowly_stopped(&app, &scene).await?;
        withdraw_consent(scene.id, attending(&scene.ada), ConsentKind::Transcript).await?;
        scene.sync(&app).await;
        assert_eq!(last_state().await?.as_deref(), Some("recording"));

        app.travel(ran_on);
        stop_recording(scene.id, &scene.ada).await?;
        scene.sync(&app).await;
        let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
        report(&app, &broken).await.assert_no_content();

        assert_eq!(last_state().await?.as_deref(), Some("failed"), "ran on for {ran_on:?}");
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_track_the_media_server_refuses_to_stop_for_minutes_is_missing_when_it_breaks_off(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let ada = attending(&scene.ada);
    scene.microphone(ada, "ada");
    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    scene.consents(ada).await?;
    scene.sync(&app).await;
    let sound = in_room(&scene.room, |room| {
        room.keeps = Some(room.captures[0].id.clone());
        room.captures[0].clone()
    });
    app.travel(200.milliseconds());
    give_consent(scene.id, ada, ConsentKind::Transcript).await?;
    for _ in 0..5 {
        app.job(SyncRecording::of(scene.id)).await.assert_failed();
        assert_eq!(states().await?, ["recording"], "no track replaces it before it stopped");
        app.travel(1.minutes());
    }

    in_room(&scene.room, |room| room.keeps = None);
    scene.sync(&app).await;
    let broken = format!("broken {} {} {}", scene.room, sound.id.as_str(), sound.track.as_str());
    report(&app, &broken).await.assert_no_content();

    assert_eq!(states().await?, ["failed", "recording"]);
    Ok(())
}
