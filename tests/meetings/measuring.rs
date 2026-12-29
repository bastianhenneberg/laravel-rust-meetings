//! How many statements reading a meeting takes, however many meetings and participants there are: the list is one,
//! a meeting with its participants, guests and consents a handful, and joining a fixed few.

use std::sync::{Arc, Mutex};

use laravel::broadcast;
use laravel::db::{self, values};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    MeetingAccount, NewMeeting, Shelf, call, calls_of, end, join, meeting, meetings_of, schedule, start_huddle,
    unseen_missed_calls,
};

use crate::common::group_of;
use crate::web::{self, User};

/// The statements that read or write from now on, without those of the transaction and without the application's
/// own reads of what an account may do (`MeetingAccount::may`), which a measurement of the package leaves out.
pub fn recording() -> Arc<Mutex<Vec<String>>> {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&statements);
    db::listen(move |query| {
        let sql = query.sql.to_lowercase();
        let counts = ["select", "insert", "update", "delete"]
            .iter()
            .any(|verb| sql.starts_with(verb))
            && !sql.contains("abilities");
        if counts && let Ok(mut seen) = seen.lock() {
            seen.push(sql);
        }
    });
    statements
}

pub fn taken(statements: &Arc<Mutex<Vec<String>>>) -> usize {
    let mut statements = statements.lock().unwrap();
    let count = statements.len();
    statements.clear();
    count
}

#[laravel::test(app = web::create_app)]
async fn reading_takes_the_same_statements_for_many_meetings_and_participants(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let crowd: Vec<Member> = (1..=50).map(|id| Member::Person(id + 1000)).collect();
    let mut last = None;
    for _ in 0..30 {
        let review = NewMeeting::titled(Title::parse("Review")?).with_members(crowd.clone());
        last = Some(schedule(ada.member(), review).await?.id);
    }
    let last = last.unwrap();
    let review = NewMeeting::titled(Title::parse("Recordable")?).allowing_recording();
    let recordable = schedule(ada.member(), review).await?.id;
    let review = NewMeeting::titled(Title::parse("Recorded")?).allowing_recording();
    let recorded = schedule(ada.member(), review).await?.id;
    db::table("meeting_recordings")
        .insert(values! {
            meeting_id: recorded,
            state: "ended",
            asks_sound: true,
            started_by_kind: "person",
            started_by_id: ada.id,
            started_at: Timestamp::now(),
            ended_at: Timestamp::now(),
        })
        .await?;
    let statements = recording();

    let listed = meetings_of(ada.member(), Shelf::Open, None).await?;
    let listing = taken(&statements);
    let present = meeting(last, &ada).await?;
    let showing = taken(&statements);
    meeting(recordable, &ada).await?;
    let showing_a_recordable_one = taken(&statements);
    meeting(recorded, &ada).await?;
    let showing_a_recorded_one = taken(&statements);
    join(last, &ada).await?;
    let joining = taken(&statements);

    assert_eq!(listed.len(), 32);
    assert_eq!(present.participants.len(), 51);
    assert_eq!(listing, 1);
    assert_eq!(showing, 5);
    assert_eq!(showing_a_recordable_one, 6);
    assert_eq!(showing_a_recorded_one, 7);
    // SQLite takes its lock with a statement of its own.
    let locking = usize::from(db::default_connection()?.driver() == db::Driver::Sqlite);
    assert!(
        joining <= 6 + locking,
        "{joining}, the first join planning the meeting's end among them"
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_calls_and_their_counter_take_one_statement_each_however_many_there_are(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let mut expected = 0;
    for more in [1, 50] {
        for _ in 0..more {
            end(call(ada.member(), grace.member()).await?.id, &ada).await?;
        }
        expected += more;
        let statements = recording();

        let calls = calls_of(grace.member(), None).await?;
        let listing = taken(&statements);
        let unseen = unseen_missed_calls(grace.member()).await?;
        let counting = taken(&statements);

        assert_eq!(calls.len(), expected.min(50));
        assert_eq!(unseen, expected as u64);
        assert_eq!((listing, counting), (1, 1));
    }
    Ok(())
}

#[laravel::test(app = web::create_app_that_records_conversations)]
async fn reading_a_call_or_a_huddle_takes_as_many_statements_as_a_recordable_meeting(
    _app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?.id;
    let huddle = start_huddle(group_of(&ada, &[&grace]).await?, ada.member())
        .await?
        .meeting
        .id;
    let statements = recording();

    for id in [called, huddle] {
        meeting(id, &ada).await?;
        assert_eq!(taken(&statements), 6);
    }
    Ok(())
}
