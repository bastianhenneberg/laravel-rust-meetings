//! Scheduled meetings: a title, a time, whom they invite, and what happens to the invited.

use laravel::broadcast;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Context, Member, Title};
use laravel_rust_meetings::{
    ENDS_BEFORE_START, Invited, LAST_HOST, LASTS_TOO_LONG, MAX_INVITED_AT_ONCE, MAX_MEETING_HOURS, MAX_MONTHS_AHEAD,
    MeetingAccount, MeetingKind, NewMeeting, STARTS_TOO_LATE, Shelf, SweepMeetings, TOO_MANY_INVITED, TellMediaServer,
    end, invite, join, meeting, meetings_of, remove, schedule, start_huddle,
};

use crate::common::{assert_invalid, count, participant_column};
use crate::web::{self, ASSISTANT, User};

fn review() -> NewMeeting {
    NewMeeting::titled(Title::parse("Sprint review").unwrap())
}

#[laravel::test(app = web::create_app)]
async fn a_scheduled_meeting_keeps_its_time_context_and_invited(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let starts = Timestamp::now() + 24.hours();

    let scheduled = schedule(
        ada.member(),
        review()
            .at(starts, Some(starts + 1.hours()))
            .with_members([grace.member(), ASSISTANT, grace.member(), ada.member()])
            .of(Context::new("project", 7)?)
            .letting_guests_in(),
    )
    .await?;

    assert_eq!(scheduled.kind, MeetingKind::Scheduled);
    assert_eq!(scheduled.title.as_deref(), Some("Sprint review"));
    assert_eq!(scheduled.context, Some(Context::new("project", 7)?));
    assert!(scheduled.allows_guests);
    assert_eq!(count("meeting_participants").await?, 3);
    assert_eq!(
        participant_column::<String>(scheduled.id, ASSISTANT, "member_kind").await?,
        Some("agent".to_owned())
    );
    let present = meeting(scheduled.id, &grace).await?;
    assert_eq!(present.participants.len(), 3);
    assert_eq!(present.guests, None);
    assert!(meeting(scheduled.id, &ada).await?.guests.is_some());
    broadcasts.assert_broadcasted_where::<laravel_rust_meetings::MeetingCreated>(|event| {
        event.channels
            == [
                format!("private-meetings.members.person.{}", grace.id),
                "private-meetings.members.agent.1".to_owned(),
            ]
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_ends_after_it_starts_and_invites_at_most_a_hundred(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let starts = Timestamp::now();
    let too_many: Vec<Member> = (1..=i64::try_from(MAX_INVITED_AT_ONCE).unwrap() + 1)
        .map(|id| Member::Person(id + 1000))
        .collect();

    let backwards = schedule(ada.member(), review().at(starts, Some(starts)))
        .await
        .unwrap_err();
    let crowded = schedule(ada.member(), review().with_members(too_many))
        .await
        .unwrap_err();

    assert_invalid(&backwards, "ends_at", ENDS_BEFORE_START);
    assert_invalid(&crowded, "members", TOO_MANY_INVITED);
    assert_eq!(count("meetings").await?, 0);
    Ok(())
}

// A slip in the year can't keep guests for decades: a meeting starts at most twelve months ahead and lasts at most a
// day, and each limit itself is fine.
#[laravel::test(app = web::create_app)]
async fn a_meeting_starts_at_most_twelve_months_ahead_and_lasts_at_most_a_day(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let latest = laravel::now().timestamp().plus(MAX_MONTHS_AHEAD.months());
    let starts = latest - 1.hours();

    let too_late = schedule(ada.member(), review().at(latest + 1.minutes(), None))
        .await
        .unwrap_err();
    let too_long = schedule(
        ada.member(),
        review().at(starts, Some(starts + MAX_MEETING_HOURS.hours() + 1.seconds())),
    )
    .await
    .unwrap_err();
    assert_invalid(&too_late, "starts_at", STARTS_TOO_LATE);
    assert_invalid(&too_long, "ends_at", LASTS_TOO_LONG);
    assert_eq!(count("meetings").await?, 0);

    schedule(
        ada.member(),
        review().at(latest, Some(latest + MAX_MEETING_HOURS.hours())),
    )
    .await?;
    assert_eq!(count("meetings").await?, 1);
    Ok(())
}

// A day counts in hours, not on the clock: from 10:00 on the Saturday before the clocks go back in Berlin, the 10:00 of
// the Sunday is 25 hours later and too late; its 09:00 is the latest end.
#[laravel::test(app = web::create_app)]
async fn a_day_lasts_twenty_four_hours_also_when_the_clocks_go_back(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let saturday_ten: Timestamp = "2027-10-30T10:00:00+02:00[Europe/Berlin]".parse()?;
    let sunday = |time: &str| -> laravel::Result<Timestamp> {
        Ok(format!("2027-10-31T{time}:00+01:00[Europe/Berlin]").parse()?)
    };

    let too_long = schedule(ada.member(), review().at(saturday_ten, Some(sunday("10:00")?)))
        .await
        .unwrap_err();
    assert_invalid(&too_long, "ends_at", LASTS_TOO_LONG);
    schedule(ada.member(), review().at(saturday_ten, Some(sunday("09:00")?))).await?;
    assert_eq!(count("meetings").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_host_invites_and_takes_out_and_a_participant_leaves(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let scheduled = schedule(ada.member(), review().with_members([grace.member()])).await?;

    let invited = invite(scheduled.id, &ada, &[alan.member(), grace.member()]).await?;
    let refused = invite(scheduled.id, &grace, &[ASSISTANT]).await.unwrap_err();
    remove(scheduled.id, &ada, alan.member()).await?;
    remove(scheduled.id, &grace, grace.member()).await?;

    assert_eq!(invited, [alan.member()]);
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(count("meeting_participants").await?, 1);
    broadcasts.assert_broadcasted_where::<Invited>(|event| {
        event.channels == [format!("private-meetings.members.person.{}", alan.id)]
    });
    queue.assert_pushed_times::<TellMediaServer>(2);
    queue.assert_pushed_where::<TellMediaServer>(|job| !job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_last_host_stays_while_others_take_part(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let scheduled = schedule(ada.member(), review().with_members([grace.member()])).await?;

    let refused = remove(scheduled.id, &ada, ada.member()).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(refused.to_string(), LAST_HOST);
    remove(scheduled.id, &grace, grace.member()).await?;
    remove(scheduled.id, &ada, ada.member()).await?;
    assert_eq!(count("meeting_participants").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn ending_closes_the_room_once_and_moves_the_meeting_to_the_past(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let scheduled = schedule(ada.member(), review()).await?;
    join(scheduled.id, &ada).await?;

    end(scheduled.id, &ada).await?;
    end(scheduled.id, &ada).await?;

    queue.assert_pushed_times::<TellMediaServer>(1);
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes());
    assert_eq!(
        meetings_of(ada.member(), Shelf::Open, None).await?,
        [] as [laravel_rust_meetings::Meeting; 0]
    );
    assert_eq!(meetings_of(ada.member(), Shelf::Past, None).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_list_shows_only_the_own_meetings_newest_first_in_pages(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let first = schedule(ada.member(), review()).await?;
    let second = schedule(ada.member(), review()).await?;
    schedule(grace.member(), review()).await?;

    let listed = meetings_of(ada.member(), Shelf::Open, None).await?;
    let older = meetings_of(ada.member(), Shelf::Open, Some(second.id)).await?;

    let ids: Vec<_> = listed.iter().map(|meeting| meeting.id).collect();
    assert_eq!(ids, [second.id, first.id]);
    assert_eq!(older.len(), 1);
    assert_eq!(older[0].id, first.id);
    Ok(())
}

// A scheduled meeting that never started leaves the open ones when it ends with its time: at its planned end, or a day
// after its planned start without one. One that started stays open until it ends, and one without a time stays open.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_never_started_is_past_once_its_time_is_over(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let now = Timestamp::now();
    let over = schedule(ada.member(), review().at(now - 2.hours(), Some(now - 1.hours()))).await?;
    let a_day_ago = schedule(ada.member(), review().at(now - 25.hours(), None)).await?;
    let today = schedule(ada.member(), review().at(now - 23.hours(), None)).await?;
    let running = schedule(ada.member(), review().at(now - 30.minutes(), Some(now + 30.minutes()))).await?;
    join(running.id, &ada).await?;
    let untimed = schedule(ada.member(), review()).await?;
    app.job(SweepMeetings::default()).await.assert_succeeded();

    let ids = async |shelf| -> laravel::Result<Vec<_>> {
        Ok(meetings_of(ada.member(), shelf, None)
            .await?
            .into_iter()
            .map(|meeting| meeting.id)
            .collect())
    };
    assert_eq!(ids(Shelf::Open).await?, [untimed.id, running.id, today.id]);
    assert_eq!(ids(Shelf::Past).await?, [a_day_ago.id, over.id]);
    Ok(())
}

// What runs now: the member's meetings that started and haven't ended, and the huddles of their conversations they
// haven't joined; not one that hasn't started, has ended, or runs in a conversation they left.
#[laravel::test(app = web::create_app)]
async fn the_running_shelf_holds_what_runs_now_for_the_member(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let started = schedule(ada.member(), review().with_members([grace.member()])).await?;
    join(started.id, &ada).await?;
    schedule(ada.member(), review().with_members([grace.member()])).await?;
    let ended = schedule(ada.member(), review().with_members([grace.member()])).await?;
    join(ended.id, &ada).await?;
    end(ended.id, &ada).await?;
    let conversation = crate::common::group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting;
    let left = crate::common::group_of(&ada, &[&grace]).await?;
    start_huddle(left, ada.member()).await?;
    laravel_rust_chat::remove_member(left, grace.member(), grace.member()).await?;

    let running: Vec<_> = meetings_of(grace.member(), Shelf::Running, None)
        .await?
        .into_iter()
        .map(|meeting| meeting.id)
        .collect();

    assert_eq!(running, [huddle.id, started.id]);
    Ok(())
}
