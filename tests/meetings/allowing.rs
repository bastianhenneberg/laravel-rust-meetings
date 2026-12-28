//! Letting a scheduled meeting be recorded after it was scheduled, and taking that back while nothing was recorded.

use laravel::broadcast;
use laravel::db::{self, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, ConsentKind, GuestName, MEETING_ENDED, MeetingAccount, MeetingId, NewMeeting, ONLY_HOSTS,
    ONLY_IF_SCHEDULED, RECORDED_ALREADY, RECORDING_NOT_SET_UP, RecordingAllowed, Records, admit, allow_recording,
    arrive, call, end, give_consent, join, schedule, start_huddle, start_recording, stop_recording,
};

use crate::common::{count, group_of, meeting_column};
use crate::scene::{Scene, attending};
use crate::web::{self, User, send};

/// A meeting `host` scheduled with `member`, without recording.
async fn without_recording(host: &User, member: &User) -> laravel::Result<MeetingId> {
    let review = NewMeeting::titled(Title::parse("Review")?)
        .with_members([member.member()])
        .letting_guests_in();
    Ok(schedule(host.member(), review).await?.id)
}

fn permission(id: MeetingId) -> String {
    format!("/meetings/{id}/recording/permission")
}

async fn allows(id: MeetingId) -> laravel::Result<Option<bool>> {
    meeting_column(id, "allows_recording").await
}

#[laravel::test(app = web::create_app)]
async fn a_host_who_may_record_allows_it_before_the_meeting_and_everyone_hears(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = without_recording(&ada, &grace).await?;
    let path = permission(id);

    for (round, (method, allowed)) in [("PUT", true), ("DELETE", false)].into_iter().enumerate() {
        // Doing it again changes nothing, and nobody hears of it.
        for _ in 0..2 {
            send(&app, method, &path, Some(&ada), None).await.assert_no_content();
            assert_eq!(allows(id).await?, Some(allowed));
        }
        broadcasts.assert_broadcasted_times::<RecordingAllowed>(round + 1);
        broadcasts.assert_broadcasted_where::<RecordingAllowed>(|event| {
            event.payload["allowed"] == allowed
                && [&ada, &grace].iter().all(|user| {
                    event
                        .channels
                        .contains(&format!("private-meetings.members.person.{}", user.id))
                })
        });
    }
    assert_eq!(count("meeting_recordings").await?, 0, "allowing starts nothing");
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn allowing_takes_the_right_to_record_and_hosting_the_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let stranger = User::recorder("Alan").await?;
    let id = without_recording(&ada, &grace).await?;
    let path = permission(id);

    for (method, before) in [("PUT", false), ("DELETE", true)] {
        db::table("meetings")
            .update(values! { allows_recording: before })
            .await?;
        send(&app, method, &path, None, None).await.assert_unauthorized();
        send(&app, method, &path, Some(&stranger), None)
            .await
            .assert_not_found();
        send(&app, method, &path, Some(&grace), None)
            .await
            .assert_forbidden()
            .assert_json_path("message", ONLY_HOSTS);
        // Ada hosts it, and may not record.
        send(&app, method, &path, Some(&ada), None).await.assert_forbidden();
        assert_eq!(allows(id).await?, Some(before), "{method}");
    }
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn neither_a_call_nor_a_huddle_nor_a_meeting_that_is_over_changes(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?.id;
    let huddle = start_huddle(group_of(&ada, &[&grace]).await?, ada.member())
        .await?
        .meeting
        .id;
    let over = without_recording(&ada, &grace).await?;
    end(over, &ada).await?;

    for id in [called, huddle] {
        send(&app, "DELETE", &permission(id), Some(&ada), None)
            .await
            .assert_forbidden()
            .assert_json_path("message", ONLY_IF_SCHEDULED);
        assert_eq!(allows(id).await?, Some(true));
    }
    send(&app, "PUT", &permission(over), Some(&ada), None)
        .await
        .assert_status(409)
        .assert_json_path("message", MEETING_ENDED);
    assert_eq!(allows(over).await?, Some(false));
    Ok(())
}

#[laravel::test(app = web::create_app_that_cant_record)]
async fn without_a_recording_service_nothing_is_allowed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = without_recording(&ada, &grace).await?;

    send(&app, "PUT", &permission(id), Some(&ada), None)
        .await
        .assert_status(409)
        .assert_json_path("message", RECORDING_NOT_SET_UP);

    assert_eq!(allows(id).await?, Some(false));
    Ok(())
}

/// Grace and Charles, a guest, came before Ada allowed it: they are asked like everyone else, and may agree only then.
#[laravel::test(app = web::create_app)]
async fn once_allowed_while_it_runs_a_host_records_and_everyone_there_may_consent(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = without_recording(&ada, &grace).await?;
    join(id, &ada).await?;
    join(id, &grace).await?;
    let charles = arrive(id, GuestName::parse("Charles")?, &[]).await?;
    admit(id, &ada, charles.id).await?;
    let charles = Attendee::Guest(charles.id);
    let recording = format!("/meetings/{id}/recording");
    send(&app, "POST", &recording, Some(&ada), None)
        .await
        .assert_forbidden();
    for attendee in [attending(&grace), charles] {
        assert!(give_consent(id, attendee, ConsentKind::Recording).await.is_err());
    }

    send(&app, "PUT", &permission(id), Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(count("meeting_consents").await?, 0, "nobody consented by that");
    send(&app, "POST", &recording, Some(&ada), None).await.assert_ok();
    for attendee in [attending(&grace), charles] {
        give_consent(id, attendee, ConsentKind::Recording).await?;
    }
    assert_eq!(count("meeting_consents").await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn recording_stays_allowed_while_anything_recorded_is_kept(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let path = permission(scene.id);
    let refused = || async {
        send(&app, "DELETE", &path, Some(&scene.ada), None)
            .await
            .assert_status(409)
            .assert_json_path("message", RECORDED_ALREADY);
        assert_eq!(allows(scene.id).await.unwrap(), Some(true));
    };

    start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
    refused().await;
    stop_recording(scene.id, &scene.ada).await?;
    refused().await;
    for (kept, table) in [
        ("recordings", "meeting_recordings"),
        ("transcripts", "meeting_transcripts"),
    ] {
        // The transcript outlives its recording.
        refused().await;
        let kept_id: i64 = db::table(table).value("id").await?.unwrap();
        let kept = format!("/meetings/{}/{kept}/{kept_id}", scene.id);
        send(&app, "DELETE", &kept, Some(&scene.ada), None)
            .await
            .assert_no_content();
    }

    send(&app, "DELETE", &path, Some(&scene.ada), None)
        .await
        .assert_no_content();
    assert_eq!(allows(scene.id).await?, Some(false));
    // Allowed or not is the meeting's; a library call goes the same way.
    allow_recording(scene.id, &scene.ada).await?;
    assert_eq!(allows(scene.id).await?, Some(true));
    Ok(())
}
