//! What the media server reports: who came into a room and who left, and that a room closed; each kept once.

use laravel::broadcast;
use laravel::event;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    AttendeeJoined, AttendeeLeft, MeetingAccount, MeetingEnded, MeetingId, NewMeeting, schedule,
};

use crate::common::{meeting_column, participant_column, room_of};
use crate::web::{self, FAKE_SIGNATURE, User};

async fn report(app: &Application, text: &str) -> TestResponse {
    app.post("/meetings/webhooks/media")
        .header("authorization", FAKE_SIGNATURE)
        .header("content-type", "text/plain")
        .body(text.to_owned())
        .await
}

async fn meeting_of(ada: &User) -> laravel::Result<MeetingId> {
    Ok(schedule(ada.member(), NewMeeting::titled(Title::parse("Review")?))
        .await?
        .id)
}

#[laravel::test(app = web::create_app)]
async fn a_report_without_the_signature_changes_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::organizer("Ada").await?;
    let id = meeting_of(&ada).await?;
    let room = room_of(id).await?;

    app.post("/meetings/webhooks/media")
        .header("authorization", "forged")
        .body(format!("joined {room} p:{}", ada.id))
        .await
        .assert_status(401);
    app.post("/meetings/webhooks/media")
        .body(format!("joined {room} p:{}", ada.id))
        .await
        .assert_status(401);

    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(false)
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_comes_and_goes_is_kept_once_however_often_it_is_reported(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let ada = User::organizer("Ada").await?;
    let id = meeting_of(&ada).await?;
    let room = room_of(id).await?;
    let joined = format!("joined {room} p:{}", ada.id);

    report(&app, &joined).await.assert_no_content();
    report(&app, &joined).await.assert_no_content();
    let first_join = participant_column::<Timestamp>(id, ada.member(), "joined_at").await?;
    report(&app, &format!("left {room} p:{}", ada.id))
        .await
        .assert_no_content();
    report(&app, &format!("left {room} p:{}", ada.id))
        .await
        .assert_no_content();
    report(&app, &joined).await.assert_no_content();

    assert!(first_join.is_some());
    assert_eq!(
        participant_column::<Timestamp>(id, ada.member(), "joined_at").await?,
        first_join
    );
    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(true)
    );
    assert!(
        participant_column::<Timestamp>(id, ada.member(), "left_at")
            .await?
            .is_some()
    );
    events.assert_dispatched_times::<AttendeeJoined>(2);
    events.assert_dispatched_times::<AttendeeLeft>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_closed_room_ends_its_meeting_and_unknown_reports_change_nothing(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let id = meeting_of(&ada).await?;
    let room = room_of(id).await?;
    report(&app, &format!("joined {room} p:{}", ada.id)).await;

    report(&app, "joined unknown-room p:1").await.assert_no_content();
    report(&app, &format!("joined {room} nobody")).await.assert_no_content();
    report(&app, &format!("joined {room} p:999999"))
        .await
        .assert_no_content();
    report(&app, "track_published").await.assert_no_content();
    report(&app, &format!("finished {room}")).await.assert_no_content();
    report(&app, &format!("finished {room}")).await.assert_no_content();

    assert!(meeting_column::<Timestamp>(id, "ended_at").await?.is_some());
    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(false)
    );
    broadcasts.assert_broadcasted_times::<MeetingEnded>(1);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["by"].is_null());
    Ok(())
}
