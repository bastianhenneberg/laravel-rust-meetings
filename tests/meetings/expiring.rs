//! A meeting whose time is up: its guests and when anyone came and left go, and the meeting with its consents once
//! nothing recorded of it is left.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::event;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    AttendanceExpired, ConsentKind, GuestName, MeetingAccount, MeetingDeleted, MeetingId, NewMeeting, PruneMeetings,
    PruneRecordings, PruneTranscripts, SweepMeetings, UNTOUCHED_DAYS, arrive, end, give_consent, join, schedule,
};

use crate::common::count;
use crate::scene::{Scene, attending};
use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
use crate::web::{self, Heard, User};

/// Every row a meeting's people leave: who took part, its guests, and what they answered to being recorded.
async fn rows_of_people() -> laravel::Result<[u64; 4]> {
    Ok([
        count("meeting_participants").await?,
        count("meeting_guests").await?,
        count("meeting_consents").await?,
        count("meeting_consent_answers").await?,
    ])
}

/// How many participants still say when they came or left.
async fn times_kept() -> laravel::Result<u64> {
    db::table("meeting_participants")
        .filter(col("joined_at").is_not_null() | col("left_at").is_not_null())
        .count()
        .await
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_goes_with_its_people_a_year_after_it_ended(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let scene = Scene::new().await?;
    arrive(scene.id, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;
    join(scene.id, &scene.grace).await?;
    give_consent(scene.id, attending(&scene.grace), ConsentKind::Transcript).await?;
    end(scene.id, &scene.ada).await?;
    app.travel(48.hours());
    let ada = User::using("Ada Later").await?;
    let later = schedule(ada.member(), NewMeeting::titled(Title::parse("Later")?))
        .await?
        .id;
    join(later, &ada).await?;
    end(later, &ada).await?;
    let before = rows_of_people().await?;

    app.travel((362 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();
    assert_eq!(count("meetings").await?, 2, "a day before the year is up");
    assert_eq!(rows_of_people().await?, before);

    app.travel(25.hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();

    let left: Vec<MeetingId> = db::table("meetings").pluck("id").await?;
    assert_eq!(left, [later]);
    assert_eq!(rows_of_people().await?, [1, 0, 0, 0]);
    events.assert_dispatched_where::<MeetingDeleted>(|deleted| deleted.meeting_id == scene.id && deleted.expired);
    events.assert_dispatched_times::<MeetingDeleted>(1);
    events.assert_not_dispatched::<AttendanceExpired>();

    app.job(PruneMeetings::default()).await.assert_succeeded();
    events.assert_dispatched_times::<MeetingDeleted>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_consents_stay_as_long_as_what_was_kept_with_them(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let id = written.scene.id;
    arrive(id, GuestName::parse("Charles")?, &[ConsentKind::Transcript]).await?;
    end(id, &written.scene.ada).await?;
    let [participants, _, consents, answers] = rows_of_people().await?;
    assert!(times_kept().await? > 0);

    app.travel((366 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();

    assert_eq!(count("meetings").await?, 1);
    assert_eq!(rows_of_people().await?, [participants, 0, consents, answers]);
    assert_eq!(times_kept().await?, 0);
    events.assert_dispatched_where::<AttendanceExpired>(|expired| expired.meeting_id == id);
    events.assert_not_dispatched::<MeetingDeleted>();
    app.job(PruneMeetings::default()).await.assert_succeeded();
    events.assert_dispatched_times::<AttendanceExpired>(1);

    app.job(PruneRecordings::default()).await.assert_succeeded();
    app.job(PruneTranscripts::default()).await.assert_succeeded();
    app.job(PruneMeetings::default()).await.assert_succeeded();

    assert_eq!(count("meetings").await?, 0);
    assert_eq!(rows_of_people().await?, [0, 0, 0, 0]);
    events.assert_dispatched_where::<MeetingDeleted>(|deleted| deleted.meeting_id == id && deleted.expired);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_prune_runs_every_day(app: Application) -> laravel::Result<()> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    listed.assert_output_contains(r#""expression":"0 0 * * *","command":"meetings.prune_meetings""#);
    Ok(())
}

// The guest's name and consent go with a meeting that never started: it ended when it missed its time, and its time is
// up a year after that.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_never_started_goes_with_its_guest_a_year_after_its_time(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let starts = Timestamp::now() + 1.hours();
    let never_held = NewMeeting::titled(Title::parse("Never held")?)
        .at(starts, Some(starts + 1.hours()))
        .letting_guests_in()
        .allowing_recording();
    let id = schedule(ada.member(), never_held).await?.id;
    arrive(id, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;

    app.travel(48.hours());
    app.job(SweepMeetings::default()).await.assert_succeeded();
    app.travel((362 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();
    assert_eq!(rows_of_people().await?, [1, 1, 1, 1], "a day before the year is up");

    app.travel((2 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();

    assert_eq!(count("meetings").await?, 0);
    assert_eq!(rows_of_people().await?, [0, 0, 0, 0]);
    Ok(())
}

// Without a planned time, it ends thirty days after anything last happened to it, and goes with its guest a year after.
#[laravel::test(app = web::create_app)]
async fn a_meeting_without_a_planned_time_goes_with_its_guest_a_year_after_nothing_happened_for_a_month(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let untimed = NewMeeting::titled(Title::parse("Whenever")?)
        .letting_guests_in()
        .allowing_recording();
    let id = schedule(ada.member(), untimed).await?.id;
    arrive(id, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;

    app.travel(((UNTOUCHED_DAYS + 2) * 24).hours());
    app.job(SweepMeetings::default()).await.assert_succeeded();
    app.travel((362 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();
    assert_eq!(rows_of_people().await?, [1, 1, 1, 1], "a day before the year is up");

    app.travel((3 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();

    assert_eq!(count("meetings").await?, 0);
    assert_eq!(rows_of_people().await?, [0, 0, 0, 0]);
    Ok(())
}

// A meeting that missed its time long before the sweep came, as before an update brought it: one sweep and one prune.
#[laravel::test(app = web::create_app)]
async fn a_meeting_missed_fifteen_months_ago_goes_at_the_first_sweep_and_prune(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let starts = Timestamp::now() + 1.hours();
    let never_held = NewMeeting::titled(Title::parse("Never held")?)
        .at(starts, None)
        .letting_guests_in()
        .allowing_recording();
    let id = schedule(ada.member(), never_held).await?.id;
    arrive(id, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;

    app.travel((15 * 30 * 24).hours());
    app.job(SweepMeetings::default()).await.assert_succeeded();
    app.job(PruneMeetings::default()).await.assert_succeeded();

    assert_eq!(count("meetings").await?, 0);
    assert_eq!(rows_of_people().await?, [0, 0, 0, 0]);
    Ok(())
}
