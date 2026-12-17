//! The meetings' jobs as a queue worker runs them, which in a debug build of laravel-rust 0.4 starts them deep in its
//! own frames: a scheduled meeting ends at its time, and a call nobody answers is missed.

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{KEPT_OPEN_MINUTES, MeetingAccount, NewMeeting, call, join, schedule};

use crate::common::{meeting_column, participant_column};
use crate::web::{self, User};

fn create_app_with_a_queue() -> Application {
    web::configure().with_env("QUEUE_CONNECTION", "database").create()
}

#[laravel::test(app = create_app_with_a_queue)]
async fn the_worker_ends_a_scheduled_meeting_at_its_time(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let starts = Timestamp::from_second(Timestamp::now().as_second())?;
    app.travel_to(starts);
    let ada = User::organizer("Ada").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).at(starts, Some(starts + 1.hours()));
    let id = schedule(ada.member(), review).await?.id;
    join(id, &ada).await?;

    app.travel((60 + KEPT_OPEN_MINUTES).minutes());
    app.command("queue:work --stop-when-empty").await.assert_successful();

    assert!(meeting_column::<Timestamp>(id, "ended_at").await?.is_some());
    Ok(())
}

#[laravel::test(app = create_app_with_a_queue)]
async fn the_worker_marks_a_call_nobody_answers_missed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    app.travel(1.minutes());
    app.command("queue:work --stop-when-empty").await.assert_successful();

    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("missed".to_owned())
    );
    assert!(meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some());
    Ok(())
}
