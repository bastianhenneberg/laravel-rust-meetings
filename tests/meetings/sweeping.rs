//! What ends a meeting nobody ended: a scheduled one that missed its time or ran past it, even one planned beyond the
//! limits, one without a planned time that nothing happened to for a month, and a huddle or a call that ran a day or
//! whose room closed without the media server reporting it.

#[path = "../../database/migrations/2027_01_02_100001_fill_in_when_something_last_happened_to_meetings.rs"]
mod fill_in_last_activity;

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ConsentKind, GuestId, GuestName, HUDDLE_OR_CALL_HOURS, KEPT_OPEN_MINUTES, MAX_MEETING_HOURS, MAX_MONTHS_AHEAD,
    MeetingAccount, MeetingEnded, MeetingId, NewMeeting, PruneMeetings, ROOM_ASKED_AFTER_MINUTES, SweepMeetings,
    TellMediaServer, UNTOUCHED_DAYS, admit, arrive, call, invite, join, remove, schedule, start_huddle, turn_away,
};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::guests::{arrive as arrive_by_link, link, path_of};
use crate::web::{self, User, asked_about, in_room, send};

fn review() -> NewMeeting {
    NewMeeting::titled(Title::parse("Sprint review").unwrap())
}

async fn ended_at(id: MeetingId) -> laravel::Result<Option<Timestamp>> {
    meeting_column::<Timestamp>(id, "ended_at").await
}

async fn sweep(app: &Application) {
    app.job(SweepMeetings::default()).await.assert_succeeded();
}

async fn last_activity_at(id: MeetingId) -> laravel::Result<Timestamp> {
    Ok(meeting_column::<Timestamp>(id, "last_activity_at").await?.unwrap())
}

/// How long a meeting without a planned time stays open while nothing happens to it.
fn untouched() -> laravel::time::Span {
    (UNTOUCHED_DAYS * 24).hours()
}

// It ends at the moment it missed its time, not when the sweep came by: a meeting's time limit counts from there.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_never_started_ends_when_it_missed_its_time(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let now = Timestamp::now();
    let over = schedule(ada.member(), review().at(now - 2.hours(), Some(now - 1.hours()))).await?;
    let a_day_ago = schedule(ada.member(), review().at(now - 25.hours(), None)).await?;
    let today = schedule(ada.member(), review().at(now - 23.hours(), None)).await?;
    let untimed = schedule(ada.member(), review()).await?;

    sweep(&app).await;

    let planned_end = meeting_column::<Timestamp>(over.id, "ends_at").await?;
    let planned_start = meeting_column::<Timestamp>(a_day_ago.id, "starts_at").await?;
    assert_eq!(ended_at(over.id).await?, planned_end);
    assert_eq!(
        ended_at(a_day_ago.id).await?,
        planned_start.map(|start| start + 24.hours())
    );
    assert_eq!(ended_at(today.id).await?, None);
    assert_eq!(ended_at(untimed.id).await?, None);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["meeting_id"] == over.id.get());

    app.travel((400 * 24).hours());
    sweep(&app).await;
    assert!(ended_at(today.id).await?.is_some());
    assert_eq!(
        ended_at(untimed.id).await?,
        Some(last_activity_at(untimed.id).await? + untouched()),
        "a meeting without a planned time misses it once nothing happened to it for a while"
    );
    Ok(())
}

// Nothing happened to it since a guest arrived: it misses its time thirty days after, and from the first second nobody
// joins, arrives or hands out a guest link that would keep it open.
#[laravel::test(app = web::create_app)]
async fn a_meeting_without_a_planned_time_misses_it_once_untouched_for_thirty_days(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let id = schedule(ada.member(), review().letting_guests_in()).await?.id;
    let link = link(&app, &ada, id, None).await;
    arrive_by_link(&app, &link, "Charles").await;
    let missed = last_activity_at(id).await? + untouched();

    app.travel((UNTOUCHED_DAYS * 24 * 60 - 1).minutes());
    sweep(&app).await;
    assert_eq!(ended_at(id).await?, None, "a minute before");

    app.travel(61.seconds());
    let joining = join(id, &ada).await.unwrap_err();
    let arriving = arrive(id, GuestName::parse("Late Lena")?, &[]).await.unwrap_err();
    let linking = send(&app, "POST", &format!("/meetings/{id}/guest-link"), Some(&ada), None).await;
    assert_eq!(joining.status(), StatusCode::CONFLICT);
    assert_eq!(arriving.status(), StatusCode::CONFLICT);
    linking.assert_status(409);
    assert_eq!(
        last_activity_at(id).await? + untouched(),
        missed,
        "a refusal is nothing happening"
    );

    sweep(&app).await;
    assert_eq!(ended_at(id).await?, Some(missed));
    assert_eq!(count("meeting_guests").await?, 1);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["meeting_id"] == id.get());
    Ok(())
}

// Each thing that happens to it on the twenty-ninth day keeps it open thirty days from then; one nothing happened to
// misses its time.
#[laravel::test(app = web::create_app)]
async fn anything_happening_to_a_meeting_without_a_planned_time_keeps_it_open(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let untimed = || review().letting_guests_in().with_members([grace.member()]);
    let mut meetings = Vec::new();
    for _ in 0..7 {
        meetings.push(schedule(ada.member(), untimed()).await?.id);
    }
    let [quiet, linked, arrived, admitted, turned_away, invited, removed] = meetings[..] else {
        unreachable!()
    };
    let waiting_in = async |id: MeetingId| -> laravel::Result<GuestId> {
        Ok(arrive(id, GuestName::parse("Charles")?, &[]).await?.id)
    };
    let (to_admit, to_turn_away) = (waiting_in(admitted).await?, waiting_in(turned_away).await?);
    remove(invited, &ada, grace.member()).await?;

    app.travel(((UNTOUCHED_DAYS - 1) * 24).hours());
    link(&app, &ada, linked, None).await;
    arrive(arrived, GuestName::parse("Lena")?, &[]).await?;
    admit(admitted, &ada, to_admit).await?;
    turn_away(turned_away, &ada, to_turn_away).await?;
    invite(invited, &ada, &[grace.member()]).await?;
    remove(removed, &ada, grace.member()).await?;

    app.travel((2 * 24).hours());
    sweep(&app).await;
    assert!(ended_at(quiet).await?.is_some());
    for id in [linked, arrived, admitted, turned_away, invited, removed] {
        assert_eq!(ended_at(id).await?, None, "meeting {id}");
    }

    app.travel(untouched());
    sweep(&app).await;
    for id in [linked, arrived, admitted, turned_away, invited, removed] {
        assert_eq!(
            ended_at(id).await?,
            Some(last_activity_at(id).await? + untouched()),
            "meeting {id}"
        );
    }
    Ok(())
}

// What happened before the update, as far as the rows tell: it was created, a guest arrived, was let in or turned away,
// or someone was invited.
#[laravel::test(app = web::create_app)]
async fn the_update_counts_from_what_last_happened_to_a_meeting_before(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let quiet = schedule(ada.member(), review()).await?.id;
    let visited = schedule(ada.member(), review().letting_guests_in()).await?.id;
    let admitted = schedule(ada.member(), review().letting_guests_in()).await?.id;
    let turned_away = schedule(ada.member(), review().letting_guests_in()).await?.id;
    let invited = schedule(ada.member(), review()).await?.id;
    let to_admit = arrive(admitted, GuestName::parse("Grace")?, &[]).await?.id;
    let to_turn_away = arrive(turned_away, GuestName::parse("Alan")?, &[]).await?.id;
    app.travel(3.hours());
    arrive(visited, GuestName::parse("Charles")?, &[]).await?;
    admit(admitted, &ada, to_admit).await?;
    turn_away(turned_away, &ada, to_turn_away).await?;
    invite(invited, &ada, &[grace.member()]).await?;
    let long_ago: Timestamp = "2000-01-01T00:00:00Z".parse()?;
    db::table("meetings")
        .update(values! { last_activity_at: long_ago })
        .await?;

    db::transaction(async |tx| fill_in_last_activity::migrate(tx).await).await?;

    let guest_column = async |id: MeetingId, column: &str| -> laravel::Result<Timestamp> {
        Ok(db::table("meeting_guests")
            .filter(db::col("meeting_id").eq(id))
            .value::<Timestamp>(column)
            .await?
            .unwrap())
    };
    assert_eq!(
        last_activity_at(quiet).await?,
        meeting_column(quiet, "created_at").await?.unwrap()
    );
    assert_eq!(
        last_activity_at(visited).await?,
        guest_column(visited, "arrived_at").await?
    );
    assert_eq!(
        last_activity_at(admitted).await?,
        guest_column(admitted, "admitted_at").await?
    );
    assert_eq!(
        last_activity_at(turned_away).await?,
        guest_column(turned_away, "turned_away_at").await?
    );
    assert_eq!(
        last_activity_at(invited).await?,
        participant_column::<Timestamp>(invited, grace.member(), "invited_at")
            .await?
            .unwrap()
    );
    Ok(())
}

// From the first second after its time, not once the sweep came by.
#[laravel::test(app = web::create_app)]
async fn nobody_joins_or_arrives_once_a_meeting_missed_its_time(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let starts = Timestamp::now() + 1.hours();
    let id = schedule(
        ada.member(),
        review().at(starts, Some(starts + 1.hours())).letting_guests_in(),
    )
    .await?
    .id;
    arrive(id, GuestName::parse("Charles")?, &[]).await?;

    app.travel((2 * 60 * 60 + 1).seconds());
    let joining = join(id, &ada).await.unwrap_err();
    let arriving = arrive(id, GuestName::parse("Late Lena")?, &[]).await.unwrap_err();

    assert_eq!(joining.status(), StatusCode::CONFLICT);
    assert_eq!(arriving.status(), StatusCode::CONFLICT);
    assert_eq!(count("meeting_guests").await?, 1);
    assert_eq!(meeting_column::<Timestamp>(id, "started_at").await?, None);
    Ok(())
}

// Before a sweep ends it, the lobby says it ended, a waiting guest learns so, and one let in early gets no token.
#[laravel::test(app = web::create_app)]
async fn a_guest_of_a_meeting_that_missed_its_time_learns_it_ended_before_a_sweep(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let starts = Timestamp::now() + 1.hours();
    let id = schedule(
        ada.member(),
        review().at(starts, Some(starts + 1.hours())).letting_guests_in(),
    )
    .await?
    .id;
    let link = link(&app, &ada, id, None).await;
    let early = arrive_by_link(&app, &link, "Charles").await;
    let waiting = arrive_by_link(&app, &link, "Lena").await;
    admit(id, &ada, GuestId::new(early["guest"]["id"].as_i64().unwrap())).await?;
    let address = |arrived: &serde_json::Value, of: &str| path_of(arrived[of].as_str().unwrap());

    app.travel((2 * 60 * 60 + 1).seconds());

    app.post(address(&early, "token_url")).await.assert_status(409);
    for guest in [&early, &waiting] {
        app.get(address(guest, "state_url"))
            .await
            .assert_ok()
            .assert_json_path("state", "ended");
    }
    let closed = app.get(&link).await;
    closed.assert_status(409);
    #[cfg(feature = "ui")]
    closed.assert_inertia().equals("closed", "ended").etc();
    assert_eq!(ended_at(id).await?, None, "no sweep came by");
    Ok(())
}

// Should its EndScheduled have been lost, it ends all the same.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_started_ends_after_its_time_without_its_job(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let now = Timestamp::now();
    let id = schedule(ada.member(), review().at(now - 30.minutes(), Some(now + 30.minutes())))
        .await?
        .id;
    join(id, &ada).await?;

    app.travel((30 + KEPT_OPEN_MINUTES - 1).minutes());
    sweep(&app).await;
    assert_eq!(ended_at(id).await?, None, "kept open past its planned end");

    app.travel(2.minutes());
    sweep(&app).await;
    assert!(ended_at(id).await?.is_some());
    Ok(())
}

// From the first second it ran past its time, before its job or a sweep ends it, nobody joins, arrives or is invited.
#[laravel::test(app = web::create_app)]
async fn nobody_comes_into_a_started_meeting_once_it_ran_past_its_time(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let now = Timestamp::now();
    let id = schedule(
        ada.member(),
        review()
            .at(now - 30.minutes(), Some(now + 30.minutes()))
            .letting_guests_in(),
    )
    .await?
    .id;
    join(id, &ada).await?;

    app.travel(((30 + KEPT_OPEN_MINUTES) * 60 - 1).seconds());
    arrive(id, GuestName::parse("Charles")?, &[]).await?;

    app.travel(1.seconds());
    let joining = join(id, &ada).await.unwrap_err();
    let arriving = arrive(id, GuestName::parse("Lena")?, &[]).await.unwrap_err();
    let inviting = invite(id, &ada, &[grace.member()]).await.unwrap_err();

    for refusal in [joining, arriving, inviting] {
        assert_eq!(refusal.status(), StatusCode::CONFLICT);
    }
    assert_eq!(count("meeting_guests").await?, 1);
    assert_eq!(count("meeting_participants").await?, 1);
    assert_eq!(ended_at(id).await?, None, "no sweep came by");
    Ok(())
}

/// A huddle of Ada's that she joined, so that its room is open; and its room.
async fn huddle() -> laravel::Result<(MeetingId, String)> {
    huddle_of(&User::using("Ada").await?).await
}

/// A huddle of `ada`'s that she joined, so that its room is open; and its room.
async fn huddle_of(ada: &User) -> laravel::Result<(MeetingId, String)> {
    let conversation = group_of(ada, &[]).await?;
    let id = start_huddle(conversation, ada.member()).await?.meeting.id;
    join(id, ada).await?;
    let room = room_of(id).await?;
    assert!(in_room(&room, |room| room.open));
    Ok((id, room))
}

#[laravel::test(app = web::create_app)]
async fn a_huddle_ends_once_its_room_closed_without_a_report(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let (id, room) = huddle().await?;
    in_room(&room, |room| room.open = false);

    app.travel((ROOM_ASKED_AFTER_MINUTES - 1).minutes());
    sweep(&app).await;
    assert_eq!(ended_at(id).await?, None, "its room may not have opened yet");

    app.travel(2.minutes());
    sweep(&app).await;
    assert!(ended_at(id).await?.is_some());
    assert_eq!(meeting_column::<i64>(id, "running_key").await?, None);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["meeting_id"] == id.get());
    queue.assert_not_pushed::<TellMediaServer>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_ends_once_its_room_closed_without_a_report(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    join(id, &ada).await?;
    in_room(&room_of(id).await?, |room| room.open = false);

    app.travel((ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    sweep(&app).await;

    assert!(ended_at(id).await?.is_some());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_huddle_whose_room_is_open_goes_on(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (id, _) = huddle().await?;

    app.travel((HUDDLE_OR_CALL_HOURS - 1).hours());
    sweep(&app).await;

    assert_eq!(ended_at(id).await?, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn while_the_media_server_cant_say_no_huddle_ends(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (id, room) = huddle().await?;
    in_room(&room, |room| {
        room.open = false;
        room.refuses = Some("rooms");
    });

    app.travel((ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    sweep(&app).await;

    assert_eq!(ended_at(id).await?, None);
    Ok(())
}

// Someone who joined between the sweep's question and its end opened the room anew: asked again, it is open.
#[laravel::test(app = web::create_app)]
async fn a_room_opened_again_since_it_was_asked_keeps_its_huddle(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (id, room) = huddle().await?;
    in_room(&room, |room| {
        room.open = false;
        room.reopens = true;
    });

    app.travel((ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    sweep(&app).await;

    assert_eq!(ended_at(id).await?, None);
    Ok(())
}

// Its room closes with whoever is still in it, and from the first second nobody joins it any more.
#[laravel::test(app = web::create_app)]
async fn a_huddle_ends_a_day_after_it_began_and_its_room_closes(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let (id, room) = huddle_of(&ada).await?;

    app.travel((HUDDLE_OR_CALL_HOURS * 60 - 1).minutes());
    sweep(&app).await;
    assert_eq!(ended_at(id).await?, None, "a minute before");

    app.travel(61.seconds());
    assert_eq!(join(id, &ada).await.unwrap_err().status(), StatusCode::CONFLICT);
    sweep(&app).await;

    assert!(ended_at(id).await?.is_some());
    assert_eq!(meeting_column::<i64>(id, "running_key").await?, None);
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| {
        event.payload["meeting_id"] == id.get() && event.payload["by"].is_null()
    });
    queue.assert_pushed_where::<TellMediaServer>(|told| told.closes() && told.room().as_str() == room);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_ends_a_day_after_it_began(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    join(id, &grace).await?;

    app.travel((HUDDLE_OR_CALL_HOURS * 60 + 1).minutes());
    sweep(&app).await;

    assert!(ended_at(id).await?.is_some());
    queue.assert_pushed_where::<TellMediaServer>(|told| told.closes());
    Ok(())
}

// Ada joins after the sweep asked, and her join hasn't opened the room yet when the sweep asks again, as when the
// media server answers late: the join keeps the huddle, not the room.
#[laravel::test(app = web::create_app)]
async fn someone_who_joins_after_the_question_keeps_the_huddle(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let (id, room) = huddle_of(&ada).await?;
    app.travel((ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    in_room(&room, |room| {
        room.open = false;
        room.refuses = Some("open");
        room.joins_when_asked = Some((id, ada.clone()));
    });

    sweep(&app).await;

    assert!(in_room(&room, |room| room.joins_when_asked.is_none()), "Ada joined");
    assert_eq!(ended_at(id).await?, None);
    Ok(())
}

// Someone joined a moment ago: the media server isn't asked about the room, which their join may not have opened yet.
#[laravel::test(app = web::create_app)]
async fn the_room_of_a_huddle_someone_just_joined_isnt_asked_about(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let (id, room) = huddle_of(&ada).await?;
    app.travel((ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    join(id, &ada).await?;
    in_room(&room, |room| room.open = false);

    sweep(&app).await;

    assert!(!asked_about(&room).iter().any(|asked| asked.starts_with("is open")));
    assert_eq!(ended_at(id).await?, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_sweep_runs_every_minute(app: Application) -> laravel::Result<()> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    listed.assert_output_contains(r#""expression":"* * * * *","command":"meetings.sweep_meetings""#);
    Ok(())
}

// A meeting planned beyond the limits before they were there, or by any other way, keeps to them all the same: an end
// in 2207 counts as a day after its start, a start in 2207 as twelve months after it was scheduled, however much
// happens to it. Its guests go a year after that.
#[laravel::test(app = web::create_app)]
async fn a_meeting_planned_beyond_the_limits_misses_its_time_within_them(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let starts = Timestamp::now() + 1.hours();
    let far_end = schedule(
        ada.member(),
        review().letting_guests_in().allowing_recording().at(starts, None),
    )
    .await?
    .id;
    let far_start = schedule(
        ada.member(),
        review().letting_guests_in().allowing_recording().at(starts, None),
    )
    .await?
    .id;
    let in_2207: Timestamp = "2207-01-01T00:00:00Z".parse()?;
    db::table("meetings")
        .filter(col("id").eq(far_end))
        .update(values! { ends_at: in_2207 })
        .await?;
    db::table("meetings")
        .filter(col("id").eq(far_start))
        .update(values! { starts_at: in_2207 })
        .await?;
    arrive(far_end, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;
    arrive(far_start, GuestName::parse("Charles")?, &[ConsentKind::Recording]).await?;
    let planned_start = meeting_column::<Timestamp>(far_end, "starts_at").await?.unwrap();
    let scheduled_at = meeting_column::<Timestamp>(far_start, "created_at").await?.unwrap();
    let latest_start = scheduled_at.plus(MAX_MONTHS_AHEAD.months());

    app.travel((MAX_MEETING_HOURS + 2).hours());
    sweep(&app).await;
    assert_eq!(
        ended_at(far_end).await?,
        Some(planned_start + MAX_MEETING_HOURS.hours())
    );
    assert_eq!(ended_at(far_start).await?, None);

    app.travel_to(latest_start);
    arrive(far_start, GuestName::parse("Ida")?, &[]).await?;
    app.travel_to(latest_start + 24.hours() + 1.seconds());
    let late = arrive(far_start, GuestName::parse("Lena")?, &[]).await.unwrap_err();
    assert_eq!(
        late.status(),
        StatusCode::CONFLICT,
        "nobody arrives once it missed its time, sweep or not"
    );
    sweep(&app).await;
    assert_eq!(ended_at(far_start).await?, Some(latest_start + 24.hours()));

    app.travel((366 * 24).hours());
    app.job(PruneMeetings::default()).await.assert_succeeded();
    assert_eq!(count("meetings").await?, 0);
    assert_eq!(count("meeting_guests").await?, 0);
    assert_eq!(count("meeting_consents").await?, 0);
    Ok(())
}
