//! What the media server reports: who came into a room and who left, and that a room closed; each kept once.

use laravel::broadcast;
use laravel::event;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, AttendeeJoined, AttendeeLeft, EndScheduled, GuestName, KEPT_OPEN_MINUTES, MeetingAccount, MeetingEnded,
    MeetingId, NewMeeting, TellMediaServer, admit, arrive, call, end, invite, join, remove, schedule, turn_away,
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
    let _broadcasts = broadcast::fake();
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
async fn a_closed_room_ends_its_call_and_unknown_reports_change_nothing(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;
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

#[laravel::test(app = web::create_app)]
async fn who_was_in_the_room_is_no_longer_there_once_a_host_ends_the_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = meeting_of(&ada).await?;
    invite(id, &ada, &[grace.member()]).await?;
    let room = room_of(id).await?;
    for user in [&ada, &grace] {
        report(&app, &format!("joined {room} p:{}", user.id)).await;
    }

    end(id, &ada).await?;

    for user in [&ada, &grace] {
        assert_eq!(
            participant_column::<bool>(id, user.member(), "is_present").await?,
            Some(false)
        );
        assert!(
            participant_column::<Timestamp>(id, user.member(), "left_at")
                .await?
                .is_some()
        );
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_empty_room_leaves_a_scheduled_meeting_open_until_an_hour_past_its_end(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let starts = Timestamp::from_second(Timestamp::now().as_second())?;
    app.travel_to(starts);
    let ada = User::organizer("Ada").await?;
    let review = NewMeeting::titled(Title::parse("Review")?)
        .at(starts, Some(starts + 1.hours()))
        .letting_guests_in();
    let id = schedule(ada.member(), review).await?.id;
    let room = room_of(id).await?;
    let ended = async || meeting_column::<Timestamp>(id, "ended_at").await;

    join(id, &ada).await?;
    queue.assert_pushed_where::<EndScheduled>(|job| {
        job.job().meeting_id() == id && job.delay() == ((60 + KEPT_OPEN_MINUTES) * 60).seconds()
    });
    report(&app, &format!("joined {room} p:{}", ada.id)).await;
    app.travel(10.minutes());
    report(&app, &format!("finished {room}")).await.assert_no_content();
    assert_eq!(ended().await?, None);
    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(false)
    );
    arrive(id, GuestName::parse("Charles")?).await?;
    join(id, &ada).await?;

    app.travel((50 + KEPT_OPEN_MINUTES - 1).minutes());
    app.job(EndScheduled::of(id)).await.assert_released_after(1.minutes());
    assert_eq!(ended().await?, None);
    broadcasts.assert_not_broadcasted::<MeetingEnded>();
    queue.assert_not_pushed::<TellMediaServer>();

    app.travel(1.minutes());
    app.job(EndScheduled::of(id)).await.assert_succeeded();
    app.job(EndScheduled::of(id)).await.assert_succeeded();
    assert!(ended().await?.is_some());
    broadcasts.assert_broadcasted_times::<MeetingEnded>(1);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["by"].is_null());
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes() && job.job().room().as_str() == room);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_scheduled_meeting_whose_end_job_runs_early_puts_it_back(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let whole = Timestamp::from_second(Timestamp::now().as_second())?;
    app.travel_to(whole + 100.milliseconds());
    let ada = User::organizer("Ada").await?;
    let starts = whole + 1.hours();
    let ends = starts + 1.hours() + 900.milliseconds();
    let id = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).at(starts, Some(ends)),
    )
    .await?
    .id;
    let ended = async || meeting_column::<Timestamp>(id, "ended_at").await;

    join(id, &ada).await?;
    queue.assert_pushed_where::<EndScheduled>(|job| {
        job.job().meeting_id() == id && job.delay() == ((2 * 60 + KEPT_OPEN_MINUTES) * 60 + 1).seconds()
    });

    app.travel(((2 * 60 + KEPT_OPEN_MINUTES) * 60).seconds());
    app.job(EndScheduled::of(id)).await.assert_released_after(1.seconds());
    assert_eq!(ended().await?, None);

    app.travel(1.seconds());
    app.job(EndScheduled::of(id)).await.assert_succeeded();
    assert!(ended().await?.is_some(), "the job put back ended the meeting");
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_scheduled_meeting_without_a_planned_end_ends_a_day_after_its_start(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let now = Timestamp::from_second(Timestamp::now().as_second())?;
    app.travel_to(now);
    let ada = User::organizer("Ada").await?;
    let starts = now - 2.hours();
    let id = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).at(starts, None),
    )
    .await?
    .id;

    join(id, &ada).await?;

    queue.assert_pushed_where::<EndScheduled>(|job| {
        job.job().meeting_id() == id && job.delay() == (22 * 60 * 60).seconds()
    });
    app.travel(22.hours());
    app.job(EndScheduled::of(id)).await.assert_succeeded();
    assert!(meeting_column::<Timestamp>(id, "ended_at").await?.is_some());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_scheduled_meeting_that_starts_late_runs_an_hour_at_least(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let now = Timestamp::from_second(Timestamp::now().as_second())?;
    app.travel_to(now);
    let ada = User::organizer("Ada").await?;
    let starts = now - 3.hours();
    let id = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).at(starts, Some(starts + 1.hours())),
    )
    .await?
    .id;

    join(id, &ada).await?;

    queue.assert_pushed_where::<EndScheduled>(|job| {
        job.job().meeting_id() == id && job.delay() == (KEPT_OPEN_MINUTES * 60).seconds()
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_comes_back_without_a_place_in_the_meeting_is_taken_out_again(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).letting_guests_in();
    let id = schedule(ada.member(), review).await?.id;
    let room = room_of(id).await?;
    invite(id, &ada, &[grace.member()]).await?;
    remove(id, &ada, grace.member()).await?;
    let waiting = arrive(id, GuestName::parse("Charles")?).await?.id;
    let away = arrive(id, GuestName::parse("Dora")?).await?.id;
    turn_away(id, &ada, away).await?;
    let welcome = arrive(id, GuestName::parse("Emmy")?).await?.id;
    admit(id, &ada, welcome).await?;
    for identity in [
        format!("p:{}", grace.id),
        format!("p:{}", alan.id),
        format!("g:{}", waiting.get()),
        format!("g:{}", away.get()),
        format!("g:{}", welcome.get()),
    ] {
        report(&app, &format!("joined {room} {identity}"))
            .await
            .assert_no_content();
    }

    let taken_out = |attendee: Attendee| {
        queue.assert_pushed_where::<TellMediaServer>(|job| {
            job.room().as_str() == room && job.removes() == Some(attendee)
        });
    };
    taken_out(Attendee::Member(grace.member()));
    taken_out(Attendee::Member(alan.member()));
    taken_out(Attendee::Guest(waiting));
    queue.assert_not_pushed_where::<TellMediaServer>(|job| job.removes() == Some(Attendee::Guest(welcome)));
    let present: Option<bool> = laravel::db::table("meeting_guests")
        .filter(laravel::db::col("id").eq(welcome))
        .value("is_present")
        .await?;
    assert_eq!(present, Some(true));
    let waiting_present: Option<bool> = laravel::db::table("meeting_guests")
        .filter(laravel::db::col("id").eq(waiting))
        .value("is_present")
        .await?;
    assert_eq!(waiting_present, Some(false));

    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_opens_the_room_of_a_meeting_that_ended_has_it_closed_again(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let id = meeting_of(&ada).await?;
    let room = room_of(id).await?;
    end(id, &ada).await?;
    let ended_at = meeting_column::<Timestamp>(id, "ended_at").await?;

    report(&app, &format!("joined {room} p:{}", ada.id))
        .await
        .assert_no_content();

    queue.assert_pushed_times::<TellMediaServer>(2);
    assert_eq!(meeting_column::<Timestamp>(id, "ended_at").await?, ended_at);
    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(false)
    );
    Ok(())
}
