//! Two changes of one meeting at the same time: they take turns on the meeting's row, and neither loses what the
//! other wrote. Only a database of its own shows it, so the tests are ignored in the suite and run on a database of
//! their own on PostgreSQL, MySQL, MariaDB and SQLite, by CI and by `scripts/concurrency.sh`. They empty the database
//! `DATABASE_URL` names instead of working on a copy, and so run only when `MEETINGS_CONCURRENCY` names it, too.

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, CallAnswer, ConsentKind, GuestName, GuestState, MarkMissed, MeetingAccount, MeetingId, Microphone,
    NewMeeting, SyncRecording, TellMediaServer, TrackId, admit, answer_call, arrive, call, end, give_consent,
    guest_state, join, schedule, start_huddle, start_recording, turn_away, withdraw_consent,
};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::web::{self, User, asked_about, in_room};

const ROUNDS: usize = 10;

fn create_app_on_the_database() -> Application {
    web::on_the_database().create()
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

        let (first, second) = tokio::join!(start_recording(id, &ada), start_recording(id, &ada));
        assert_eq!(first?.id, second?.id, "round {round}");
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
        start_recording(id, &ada).await?;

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
        .filter(col("migration").like("2026_12_28_10000%") | col("migration").like("2026_12_30_10000%"))
        .delete()
        .await?;
    assert_eq!(forgotten, 8);
    Ok(())
}
