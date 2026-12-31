//! Two changes of one meeting at the same time: they take turns on the meeting's row, and neither loses what the
//! other wrote. Only a database of its own shows it, so the tests are ignored in the suite and run on a database of
//! their own on PostgreSQL, MySQL, MariaDB and SQLite, by CI and by `scripts/concurrency.sh`. They empty the database
//! `DATABASE_URL` names instead of working on a copy, and so run only when `MEETINGS_CONCURRENCY` names it, too.

#[path = "../../database/migrations/2027_01_06_100000_create_meeting_suspended_members_table.rs"]
mod create_suspended_members;

use std::time::Duration;

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, CallAnswer, ConsentKind, GuestName, GuestState, MarkMissed, MeetingAccount, MeetingId, Microphone,
    NewMeeting, RecheckRooms, Recording, Records, SyncRecording, TellMediaServer, TrackId, admit, answer_call, arrive,
    call, disallow_recording, end, give_consent, guest_state, hang_up, invite, join, remove, schedule, start_huddle,
    start_recording, turn_away, withdraw_consent,
};
use tokio::sync::Notify;

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::web::{self, User, asked_about, bar, in_room, let_back_in, report};

const ROUNDS: usize = 10;

fn create_app_on_the_database() -> Application {
    web::on_the_database().create()
}

fn create_app_that_records_conversations_on_the_database() -> Application {
    web::recording_conversations_on_the_database().create()
}

/// Stops a test that empties the database `DATABASE_URL` names unless `MEETINGS_CONCURRENCY` names the same one: a
/// database handed over for it, never one that only happens to be configured.
fn given_a_database_of_its_own() {
    let given = std::env::var("MEETINGS_CONCURRENCY").ok();
    assert!(
        given.is_some() && given == std::env::var("DATABASE_URL").ok(),
        "empties the database of DATABASE_URL: runs only when MEETINGS_CONCURRENCY names the same database, as \
         scripts/concurrency.sh and CI do"
    );
}

async fn fresh(app: &Application) {
    given_a_database_of_its_own();
    app.command("migrate:fresh --force").await.assert_successful();
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn two_members_who_start_a_huddle_at_once_meet_in_one(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let conversation = group_of(&ada, &[&grace]).await?;
        let (first, second) = tokio::join!(
            start_huddle(conversation, ada.member()),
            start_huddle(conversation, grace.member())
        );
        let (first, second) = (first?, second?);
        assert_eq!(first.meeting.id, second.meeting.id, "round {round}");
        assert!(first.is_new != second.is_new, "round {round}");
        assert!(
            participant_column::<String>(first.meeting.id, grace.member(), "role")
                .await?
                .is_some()
        );
        assert!(
            participant_column::<String>(first.meeting.id, ada.member(), "role")
                .await?
                .is_some()
        );
    }
    assert_eq!(count("meetings").await?, u64::try_from(ROUNDS).unwrap());
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn two_first_joins_and_letting_a_guest_in_at_once_all_go_through(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let meeting = schedule(
            ada.member(),
            NewMeeting::titled(Title::parse("Review")?)
                .with_members([grace.member()])
                .letting_guests_in(),
        )
        .await?;
        let guest = arrive(meeting.id, GuestName::parse("Charles").unwrap(), &[]).await?;
        let (by_ada, by_grace, admitted) = tokio::join!(
            join(meeting.id, &ada),
            join(meeting.id, &grace),
            admit(meeting.id, &ada, guest.id)
        );
        by_ada?;
        by_grace?;
        admitted?;
        let room = room_of(meeting.id).await?;
        let opened = asked_about(&room)
            .iter()
            .filter(|asked| asked.starts_with("open"))
            .count();
        assert_eq!(opened, 2, "round {round}");
        assert!(meeting_column::<Timestamp>(meeting.id, "started_at").await?.is_some());
        assert_eq!(
            guest_state(meeting.id, guest.id).await?,
            GuestState::Admitted,
            "round {round}"
        );
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn letting_a_guest_in_and_turning_them_away_at_once_ends_with_them_away(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).letting_guests_in(),
    )
    .await?;
    laravel_rust_meetings::invite(meeting.id, &ada, &[grace.member()]).await?;
    laravel::db::table("meeting_participants")
        .filter(laravel::db::col("member_id").eq(grace.id))
        .update(laravel::db::values! { role: "host" })
        .await?;

    for round in 0..ROUNDS {
        let guest = arrive(meeting.id, GuestName::parse("Charles").unwrap(), &[]).await?;
        let (admitted, turned) = tokio::join!(
            admit(meeting.id, &ada, guest.id),
            turn_away(meeting.id, &grace, guest.id)
        );
        turned?;
        assert_eq!(
            guest_state(meeting.id, guest.id).await?,
            GuestState::TurnedAway,
            "round {round}"
        );
        let admitted_at: Option<Timestamp> = laravel::db::table("meeting_guests")
            .filter(laravel::db::col("id").eq(guest.id))
            .value("admitted_at")
            .await?;
        match admitted {
            Ok(()) => assert!(admitted_at.is_some(), "round {round}"),
            Err(error) => {
                assert_eq!(error.status(), StatusCode::CONFLICT, "round {round}");
                assert!(admitted_at.is_none(), "round {round}");
            }
        }
        // Let in before they were turned away, the guest may have joined: turning them away takes them out.
        let guest_out = Some(Attendee::Guest(guest.id));
        if admitted_at.is_some() {
            queue.assert_pushed_where::<TellMediaServer>(|job| job.removes() == guest_out);
        } else {
            queue.assert_not_pushed_where::<TellMediaServer>(|job| job.removes() == guest_out);
        }
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_join_while_the_meeting_ends_comes_before_the_end_or_not_at_all(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let meeting = schedule(
            ada.member(),
            NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
        )
        .await?;
        let (joined, ended) = tokio::join!(join(meeting.id, &grace), end(meeting.id, &ada));
        ended?;
        let started_at = meeting_column::<Timestamp>(meeting.id, "started_at").await?;
        let ended_at = meeting_column::<Timestamp>(meeting.id, "ended_at").await?.unwrap();
        match joined {
            Ok(_) => assert!(started_at.is_some_and(|started| started <= ended_at), "round {round}"),
            Err(error) => {
                assert_eq!(error.status(), StatusCode::CONFLICT, "round {round}");
                assert_eq!(started_at, None, "round {round}");
            }
        }
    }
    Ok(())
}

/// Takes from `user` the right to use meetings, as the application does, and runs the job it dispatches then.
async fn loses_the_right(app: &Application, user: &User) -> laravel::Result<()> {
    bar(user.member()).await?;
    app.job(RecheckRooms::of(user.member())).await.assert_succeeded();
    Ok(())
}

// Whichever comes first, the token she may hold lets her stay in no room.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_join_as_the_member_loses_the_right_leaves_them_in_no_room(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]);
        let id = schedule(ada.member(), review).await?.id;
        let (joined, lost) = tokio::join!(join(id, &grace), loses_the_right(&app, &grace));
        joined?;
        lost?;
        let room = room_of(id).await?;
        report(&app, &format!("joined {room} {}", grace.member())).await;
        assert_eq!(
            participant_column::<bool>(id, grace.member(), "is_present").await?,
            Some(false),
            "round {round}"
        );
        let_back_in(grace.member()).await?;
    }
    Ok(())
}

/// Starts `late` while another transaction holds the row of the meeting `id`, which then makes `change` and commits:
/// `late` has to wait for it and see what it changed.
async fn waits_for<T>(
    id: MeetingId,
    change: impl AsyncFnOnce() -> laravel::Result<()>,
    late: impl IntoFuture<Output = T>,
) -> laravel::Result<T> {
    let held = Notify::new();
    let holder = db::transaction(async |_| {
        db::table("meetings")
            .filter(col("id").eq(id))
            .update(values! { id: col("id") })
            .await?;
        held.notify_one();
        // Long enough for `late` to read what it reads before it waits.
        tokio::time::sleep(Duration::from_millis(300)).await;
        change().await
    });
    let (changed, late) = tokio::join!(holder, async {
        held.notified().await;
        late.await
    });
    changed?;
    Ok(late)
}

// Asked before the lock, the application's answer would be the one from before she lost the right.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn who_comes_in_while_they_lose_the_right_is_taken_out_again(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]);
    let id = schedule(ada.member(), review).await?.id;
    join(id, &grace).await?;
    let coming = format!("joined {} {}", room_of(id).await?, grace.member());

    waits_for(id, async || bar(grace.member()).await, report(&app, &coming))
        .await?
        .assert_no_content();

    assert_eq!(
        participant_column::<bool>(id, grace.member(), "is_present").await?,
        Some(false)
    );
    let gone = Attendee::Member(grace.member());
    queue.assert_pushed_where::<TellMediaServer>(|told| told.removes() == Some(gone));
    Ok(())
}

// SQLite cancels a transaction that read before another wrote and runs it again, so there it holds without the lock.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn leaving_the_rooms_waits_for_the_meeting_and_leaves_one_that_ended_meanwhile(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]);
    let id = schedule(ada.member(), review).await?.id;
    join(id, &ada).await?;
    join(id, &grace).await?;
    report(&app, &format!("joined {} {}", room_of(id).await?, grace.member())).await;
    bar(grace.member()).await?;

    let leaving = app.job(RecheckRooms::of(grace.member()));
    waits_for(id, async || end(id, &ada).await.map(drop), leaving)
        .await?
        .assert_succeeded();

    let gone = Attendee::Member(grace.member());
    queue.assert_not_pushed_where::<TellMediaServer>(|told| told.removes() == Some(gone));
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn who_is_back_while_the_job_waits_for_the_meeting_stays_in_it(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    bar(grace.member()).await?;

    let leaving = app.job(RecheckRooms::of(grace.member()));
    waits_for(id, async || let_back_in(grace.member()).await, leaving)
        .await?
        .assert_succeeded();

    assert_eq!(meeting_column::<Timestamp>(id, "ended_at").await?, None);
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_call_accepted_as_its_callee_loses_the_right_ends(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let id = call(ada.member(), grace.member()).await?.id;
        bar(grace.member()).await?;
        let (accepted, left) = tokio::join!(
            answer_call(id, grace.member(), CallAnswer::Accept),
            app.job(RecheckRooms::of(grace.member()))
        );
        left.assert_succeeded();
        let state = participant_column::<String>(id, grace.member(), "call_state").await?;
        match accepted {
            Ok(()) => assert_eq!(state.as_deref(), Some("accepted"), "round {round}"),
            Err(error) => {
                assert_eq!(error.status(), StatusCode::CONFLICT, "round {round}");
                assert_eq!(state.as_deref(), Some("missed"), "round {round}");
            }
        }
        assert!(
            meeting_column::<Timestamp>(id, "ended_at").await?.is_some(),
            "round {round}"
        );
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_call_accepted_as_it_rings_out_is_either_taken_or_missed(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let called = call(ada.member(), grace.member()).await?;
        let (accepted, rang_out) = tokio::join!(
            answer_call(called.id, grace.member(), CallAnswer::Accept),
            app.job(MarkMissed::of(called.id))
        );
        rang_out.assert_succeeded();
        let state = participant_column::<String>(called.id, grace.member(), "call_state").await?;
        let ended_at = meeting_column::<Timestamp>(called.id, "ended_at").await?;
        match accepted {
            Ok(()) => {
                assert_eq!(state.as_deref(), Some("accepted"), "round {round}");
                assert_eq!(ended_at, None, "round {round}");
            }
            Err(error) => {
                assert_eq!(error.status(), StatusCode::CONFLICT, "round {round}");
                assert_eq!(state.as_deref(), Some("missed"), "round {round}");
                assert!(ended_at.is_some(), "round {round}");
            }
        }
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_call_accepted_as_its_callee_is_taken_out_ends_without_them(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for round in 0..ROUNDS {
        let called = call(ada.member(), grace.member()).await?;
        let (accepted, taken_out) = tokio::join!(
            answer_call(called.id, grace.member(), CallAnswer::Accept),
            remove(called.id, &ada, grace.member())
        );
        taken_out?;
        if let Err(error) = accepted {
            assert_eq!(error.status(), StatusCode::NOT_FOUND, "round {round}");
        }
        assert_eq!(
            participant_column::<String>(called.id, grace.member(), "member_kind").await?,
            None,
            "round {round}"
        );
        assert!(
            meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some(),
            "round {round}"
        );
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_call_hung_up_as_a_third_is_invited_ends_or_goes_on_with_them(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;

    for round in 0..ROUNDS {
        let called = call(ada.member(), grace.member()).await?;
        answer_call(called.id, grace.member(), CallAnswer::Accept).await?;
        let third = [alan.member()];
        let (ended, invited) = tokio::join!(hang_up(called.id, grace.member()), invite(called.id, &ada, &third));
        let ended = ended?;
        match invited {
            Ok(_) => assert!(!ended, "round {round}"),
            Err(error) => {
                assert_eq!(error.status(), StatusCode::CONFLICT, "round {round}");
                assert!(ended, "round {round}");
            }
        }
        assert_eq!(
            meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some(),
            ended,
            "round {round}"
        );
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn two_hosts_who_start_recording_at_once_start_one_and_record_each_track_once(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;

    for round in 0..ROUNDS {
        let id = recordable(&ada).await?;
        let room = room_of(id).await?;
        let attendee = Attendee::Member(ada.member());
        give_consent(id, attendee, ConsentKind::Recording).await?;
        in_room(&room, |fake| fake.microphones.push(microphone(attendee, &room)));

        let (first, second) = tokio::join!(
            start_recording(id, &ada, Records::Sound),
            start_recording(id, &ada, Records::Sound)
        );
        starts_one(first, second, round);
        let (one, other) = tokio::join!(app.job(SyncRecording::of(id)), app.job(SyncRecording::of(id)));
        one.assert_succeeded();
        other.assert_succeeded();

        assert_eq!(in_room(&room, |fake| fake.captures.len()), 1, "round {round}");
        let asked = asked_about(&room)
            .iter()
            .filter(|line| line.starts_with("record "))
            .count();
        assert_eq!(asked, 1, "round {round}");
    }
    assert_eq!(count("meeting_recordings").await?, u64::try_from(ROUNDS).unwrap());
    assert_eq!(count("meeting_recording_tracks").await?, u64::try_from(ROUNDS).unwrap());
    Ok(())
}

// The meeting's row is locked by both: either the recording runs and it stays allowed, or neither.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_recording_started_as_it_is_disallowed_runs_only_where_it_stays_allowed(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;

    for round in 0..ROUNDS {
        let id = recordable(&ada).await?;
        let (started, disallowed) =
            tokio::join!(start_recording(id, &ada, Records::Sound), disallow_recording(id, &ada));
        assert_ne!(started.is_ok(), disallowed.is_ok(), "round {round}");
        let running = db::table("meeting_recordings")
            .filter(col("meeting_id").eq(id))
            .exists()
            .await?;
        assert_eq!(
            meeting_column::<bool>(id, "allows_recording").await?,
            Some(running),
            "round {round}"
        );
    }
    Ok(())
}

/// Of two who start recording at once, one does, and the other hears that a recording runs.
fn starts_one(first: laravel::Result<Recording>, second: laravel::Result<Recording>, round: usize) {
    let refused = match (first, second) {
        (Ok(_), Err(refused)) | (Err(refused), Ok(_)) => refused,
        both => panic!("round {round}: {both:?}"),
    };
    assert_eq!(refused.status(), StatusCode::CONFLICT, "round {round}: {refused}");
}

/// A call between `ada` and `grace`, who are both in its room.
async fn both_in_a_call(app: &Application, ada: &User, grace: &User) -> laravel::Result<MeetingId> {
    let id = call(ada.member(), grace.member()).await?.id;
    answer_call(id, grace.member(), CallAnswer::Accept).await?;
    let room = room_of(id).await?;
    for user in [ada, grace] {
        join(id, user).await?;
        web::report(app, &format!("joined {room} {}", user.member()))
            .await
            .assert_no_content();
    }
    Ok(id)
}

#[laravel::test(app = create_app_that_records_conversations_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn both_who_start_recording_their_call_at_once_start_one(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::recorder("Grace").await?;

    for round in 0..ROUNDS {
        let id = both_in_a_call(&app, &ada, &grace).await?;
        let (first, second) = tokio::join!(
            start_recording(id, &ada, Records::Sound),
            start_recording(id, &grace, Records::Sound)
        );
        starts_one(first, second, round);
        hang_up(id, ada.member()).await?;
    }
    assert_eq!(count("meeting_recordings").await?, u64::try_from(ROUNDS).unwrap());
    Ok(())
}

#[laravel::test(app = create_app_that_records_conversations_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_recording_started_as_the_call_is_hung_up_ends_with_it_or_never_starts(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;

    for round in 0..ROUNDS {
        let id = both_in_a_call(&app, &ada, &grace).await?;
        let (started, hung_up) = tokio::join!(start_recording(id, &grace, Records::Sound), hang_up(id, ada.member()));
        hung_up?;
        if let Err(refused) = started {
            assert_eq!(refused.status(), StatusCode::CONFLICT, "round {round}");
        }
        let running = db::table("meeting_recordings")
            .filter(col("ended_at").is_null())
            .count()
            .await?;
        assert_eq!(running, 0, "round {round}");
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_consent_withdrawn_as_its_track_starts_leaves_nothing_recorded(app: Application) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;

    for round in 0..ROUNDS {
        let id = recordable(&ada).await?;
        let room = room_of(id).await?;
        let attendee = Attendee::Member(ada.member());
        give_consent(id, attendee, ConsentKind::Recording).await?;
        in_room(&room, |fake| fake.microphones.push(microphone(attendee, &room)));
        start_recording(id, &ada, Records::Sound).await?;

        let (synced, withdrawn) = tokio::join!(
            app.job(SyncRecording::of(id)),
            withdraw_consent(id, attendee, ConsentKind::Recording)
        );
        synced.assert_succeeded();
        withdrawn?;
        // The job the withdrawal dispatched, which the faked queue keeps.
        app.job(SyncRecording::of(id)).await.assert_succeeded();

        assert_eq!(in_room(&room, |fake| fake.captures.len()), 0, "round {round}");
        let shown = in_room(&room, |fake| fake.notice.recording.clone());
        assert_eq!(shown.map(|recorded| recorded.attendees.len()), Some(0), "round {round}");
    }
    let open = db::table("meeting_recording_tracks")
        .filter(col("open_track_id").is_not_null() | col("withdrawn_at").is_null())
        .count()
        .await?;
    assert_eq!(open, 0);
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_transcript_withdrawn_while_it_is_written_down_keeps_no_line_of_it(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, Written};
    use crate::web::{Heard, fake_disks};

    let _disks = fake_disks();
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let said: Vec<(u64, u64, &'static str)> = (0..45)
        .map(|second| (second * 1000, second * 1000 + 500, "ja"))
        .collect();

    for round in 0..ROUNDS {
        let ada = Heard::Says(ADA_SAYS.to_vec());
        let written =
            Written::on_faked_disks(&app, Records::SoundAndTranscript, ada, Heard::Slowly(said.clone())).await?;
        let grace = Attendee::Member(written.scene.grace.member());

        // The withdrawal comes at another point of the run each round: before a block, between two, or after the last.
        let later = std::time::Duration::from_millis(20 * u64::try_from(round).unwrap_or_default());
        let (run, withdrawn) = tokio::join!(written.transcribes(&app), async {
            tokio::time::sleep(later).await;
            withdraw_consent(written.scene.id, grace, ConsentKind::Transcript).await
        });
        run.assert_succeeded();
        withdrawn?;

        let of_grace = db::table("meeting_transcript_speakers")
            .filter(col("attendee_id").eq(written.scene.grace.id))
            .count()
            .await?;
        assert_eq!(of_grace, 0, "round {round}");
        let lines = db::table("meeting_transcript_lines")
            .filter(col("transcript_id").eq(written.transcript))
            .count()
            .await?;
        assert_eq!(lines, 2, "Ada's alone, round {round}");
        let waiting = db::table("meeting_recording_tracks")
            .filter(col("transcript_state").eq("pending"))
            .count()
            .await?;
        assert_eq!(waiting, 0, "round {round}");
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_transcript_whose_time_is_up_while_it_is_written_down_keeps_no_line_and_no_track_waiting(
    app: Application,
) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, Written};
    use crate::web::{Heard, fake_disks};
    use laravel_rust_meetings::PruneTranscripts;

    let _disks = fake_disks();
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let said: Vec<(u64, u64, &'static str)> = (0..45)
        .map(|second| (second * 1000, second * 1000 + 500, "ja"))
        .collect();

    for round in 0..ROUNDS {
        let ada = Heard::Says(ADA_SAYS.to_vec());
        let written =
            Written::on_faked_disks(&app, Records::SoundAndTranscript, ada, Heard::Slowly(said.clone())).await?;
        app.travel(366.days());

        // The daily prune comes at another point of the run each round: before a block, between two, or after the last.
        let later = std::time::Duration::from_millis(20 * u64::try_from(round).unwrap_or_default());
        let (runs, pruned) = tokio::join!(written.transcribes(&app), async {
            tokio::time::sleep(later).await;
            app.job(PruneTranscripts::default()).await
        });
        runs.assert_succeeded();
        pruned.assert_succeeded();

        let lines = db::table("meeting_transcript_lines")
            .filter(col("transcript_id").eq(written.transcript))
            .count()
            .await?;
        assert_eq!(lines, 0, "round {round}");
        assert_eq!(count("meeting_transcripts").await?, 0, "round {round}");
        let waiting = db::table("meeting_recording_tracks")
            .filter(col("transcript_state").eq("pending"))
            .count()
            .await?;
        assert_eq!(waiting, 0, "round {round}");
    }
    Ok(())
}

#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn two_runs_of_one_track_at_once_write_each_line_once(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, Written};
    use crate::web::{Heard, fake_disks};
    use laravel_rust_meetings::TranscribeTrack;

    let _disks = fake_disks();
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let said: Vec<(u64, u64, &'static str)> = (0..45)
        .map(|second| (second * 1000, second * 1000 + 500, "ja"))
        .collect();

    for round in 0..ROUNDS {
        let ada = Heard::Says(ADA_SAYS.to_vec());
        let written =
            Written::on_faked_disks(&app, Records::SoundAndTranscript, ada, Heard::Slowly(said.clone())).await?;
        let grace: i64 = db::table("meeting_recording_tracks")
            .filter(col("keeps_sound").eq(false))
            .filter(col("transcript_state").eq("pending"))
            .value("id")
            .await?
            .unwrap_or_default();

        let (first, second) = tokio::join!(app.job(TranscribeTrack::of(grace)), app.job(TranscribeTrack::of(grace)));
        first.assert_succeeded();
        second.assert_succeeded();

        let starts: Vec<i64> = db::table("meeting_transcript_lines")
            .filter(col("transcript_id").eq(written.transcript))
            .order_by("start_ms")
            .pluck("start_ms")
            .await?;
        let mut once = starts.clone();
        once.dedup();
        assert_eq!(starts, once, "round {round}");
        assert_eq!(starts.len(), said.len(), "round {round}");
        let done = db::table("meeting_recording_tracks")
            .filter(col("id").eq(grace))
            .filter(col("transcript_state").eq("done"))
            .count()
            .await?;
        assert_eq!(done, 1, "round {round}");
    }
    Ok(())
}

// MySQL and MariaDB find a line only once it is committed, which no other test does: here each write is.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn a_search_finds_the_words_of_a_transcript_on_every_database(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
    use crate::web::{Heard, fake_disks};
    use laravel_rust_meetings::search_transcripts;

    let _disks = fake_disks();
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (ada, grace) = (Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec()));
    let written = Written::on_faked_disks(&app, Records::SoundAndTranscript, ada, grace).await?;
    written.transcribes(&app).await.assert_succeeded();

    let found = search_transcripts(&written.scene.grace, "Morgen", None).await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].speaker, "Grace");
    assert_eq!(search_transcripts(&written.scene.grace, "fangen", None).await?.len(), 1);
    assert_eq!(search_transcripts(&written.lin, "Morgen", None).await?.len(), 0);
    assert_eq!(search_transcripts(&written.scene.grace, "Abend", None).await?.len(), 0);
    Ok(())
}

/// A meeting Ada hosts, which allows recording and runs.
async fn recordable(ada: &User) -> laravel::Result<MeetingId> {
    let review = NewMeeting::titled(Title::parse("Review")?).allowing_recording();
    let id = schedule(ada.member(), review).await?.id;
    join(id, ada).await?;
    Ok(id)
}

fn microphone(attendee: Attendee, room: &str) -> Microphone {
    Microphone {
        attendee,
        track: TrackId::new(format!("TR-{room}")),
    }
}

// Nobody is at work here at the same time: it takes tables apart, which MySQL commits at once.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn the_migrations_of_recordings_keep_the_meetings_and_consents_that_were_there(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let id = schedule(ada.member(), NewMeeting::titled(Title::parse("Review")?))
        .await?
        .id;
    back_to_before_recordings().await?;
    let given = Timestamp::from_second(1_766_000_000)?;
    let withdrawn = given + 1.hours();
    for (attendee, withdrawn_at) in [(1, None), (2, Some(withdrawn))] {
        db::table("meeting_consents")
            .insert(values! {
                meeting_id: id,
                attendee_kind: "person",
                attendee_id: attendee,
                kind: "recording",
                given_at: given,
                withdrawn_at: withdrawn_at,
            })
            .await?;
    }

    app.command("migrate --force").await.assert_successful();

    for (attendee, withdrawn_at) in [(1, None), (2, Some(withdrawn))] {
        let kept = || db::table("meeting_consents").filter(col("attendee_id").eq(attendee));
        assert_eq!(kept().value::<Timestamp>("given_at").await?, Some(given));
        assert_eq!(kept().value::<Timestamp>("withdrawn_at").await?, withdrawn_at);
        assert_eq!(kept().value::<Timestamp>("declined_at").await?, None);
    }
    assert_eq!(meeting_column::<bool>(id, "allows_recording").await?, Some(false));
    let answers: Vec<(String, Timestamp)> = db::table("meeting_consent_answers")
        .select(["answer", "answered_at"])
        .order_by(col("answered_at").asc())
        .order_by(col("answer").asc())
        .get()
        .await?;
    assert_eq!(
        answers,
        [
            ("given".to_owned(), given),
            ("given".to_owned(), given),
            ("withdrawn".to_owned(), withdrawn)
        ],
        "each answer kept so far, as its attendee gave it"
    );
    let answered = |attendee: i64, given_at: Option<Timestamp>, declined_at: Option<Timestamp>| {
        db::table("meeting_consents").insert(values! {
            meeting_id: id,
            attendee_kind: "person",
            attendee_id: attendee,
            kind: "recording",
            given_at: given_at,
            declined_at: declined_at,
        })
    };
    answered(3, None, Some(given)).await?;
    assert!(answered(4, None, None).await.is_err(), "an answer is a yes or a no");
    assert!(answered(5, Some(given), Some(given)).await.is_err(), "and not both");
    let unknown = db::table("meeting_consents").insert(values! {
        meeting_id: id,
        attendee_kind: "person",
        attendee_id: 6,
        kind: "photos",
        given_at: given,
    });
    assert!(unknown.await.is_err(), "the checks of before still hold");
    Ok(())
}

/// Takes the migrations of recordings back, as an application has its tables before it updates the package.
async fn back_to_before_recordings() -> laravel::Result<()> {
    db::transaction(async |tx| {
        for transcripts in [
            "meeting_transcript_readers",
            "meeting_transcript_lines",
            "meeting_transcript_speakers",
            "meeting_transcripts",
        ] {
            tx.schema().drop(transcripts).await?;
        }
        tx.schema().drop("meeting_consent_answers").await?;
        tx.schema().drop("meeting_recording_listeners").await?;
        tx.schema().drop("meeting_recording_tracks").await?;
        tx.schema().drop("meeting_recordings").await?;
        tx.schema()
            .alter("meeting_consents", |table| {
                table.drop_check("meeting_consents_answer_check");
            })
            .await?;
        tx.schema()
            .alter("meeting_consents", |table| {
                table.drop_column("declined_at");
                table.timestamp("given_at").change();
            })
            .await?;
        tx.schema()
            .alter("meetings", |table| {
                table.drop_column("allows_recording");
            })
            .await
    })
    .await?;
    let forgotten = db::table("migrations")
        .filter(
            col("migration").like("2026_12_28_10000%")
                | col("migration").like("2026_12_30_10000%")
                | col("migration").like("2026_12_31_10000%"),
        )
        .delete()
        .await?;
    assert_eq!(forgotten, 14);
    Ok(())
}

// An application that comes from 0.16 has rows in the table, and may have let one of them back in since.
#[laravel::test(app = create_app_on_the_database)]
#[ignore = "needs a database of its own, named in MEETINGS_CONCURRENCY"]
async fn dropping_the_suspended_members_leaves_who_may_be_in_meetings_to_the_application(
    app: Application,
) -> laravel::Result<()> {
    fresh(&app).await;
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member(), alan.member()]);
    let id = schedule(ada.member(), review).await?.id;
    join(id, &ada).await?;
    back_to_suspended_members().await?;
    for user in [&grace, &alan] {
        db::table("meeting_suspended_members")
            .insert(values! { member_kind: "person", member_id: user.id, suspended_at: Timestamp::now() })
            .await?;
    }
    bar(alan.member()).await?;

    app.command("migrate --force").await.assert_successful();

    assert!(
        !db::default_connection()?
            .schema()
            .has_table("meeting_suspended_members")
            .await?
    );
    assert_eq!(count("meeting_participants").await?, 3);
    let room = room_of(id).await?;
    for (user, may) in [(&grace, true), (&alan, false)] {
        report(&app, &format!("joined {room} {}", user.member()))
            .await
            .assert_no_content();
        assert_eq!(participant_column(id, user.member(), "is_present").await?, Some(may));
    }
    Ok(())
}

/// Takes the migration that drops the suspended members back, as an application has its tables from 0.16.0 to 0.17.1.
async fn back_to_suspended_members() -> laravel::Result<()> {
    db::transaction(async |tx| create_suspended_members::migrate(tx).await).await?;
    let forgotten = db::table("migrations")
        .filter(col("migration").eq("2027_01_07_100000_drop_meeting_suspended_members_table"))
        .delete()
        .await?;
    assert_eq!(forgotten, 1);
    Ok(())
}
