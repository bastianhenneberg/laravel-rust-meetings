//! The one order every change of a meeting keeps: transaction, lock the meeting's row, read, check, write.
//!
//! Two changes of one meeting then take turns: a host who lets a guest in and another who turns them away, a join and
//! the end, an answer to a call and the job that marks it missed.

use laravel::db::{self, Driver, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::MeetingId;
use crate::messages::MEETING_ENDED;
use crate::refused::not_now;
use crate::rows::MeetingRow;

/// How often a change runs again when the database cancels its transaction for another one, such as MySQL for a
/// deadlock, or SQLite when its busy timeout runs out.
pub(crate) const ATTEMPTS: u32 = 5;

/// The meeting `id`, locked against other changes until the transaction ends; `404` when it isn't there.
pub(crate) async fn locked(id: MeetingId) -> laravel::Result<MeetingRow> {
    locked_if_there(id).await?.or_abort(404)
}

/// The meeting `id`, locked as [`locked`] does, for a job that may run after it was deleted.
pub(crate) async fn locked_if_there(id: MeetingId) -> laravel::Result<Option<MeetingRow>> {
    lock_on_sqlite(id).await?;
    db::table("meetings")
        .filter(col("id").eq(id))
        .lock_for_update()
        .first()
        .await
}

/// Takes SQLite's lock for a change of the meeting `id` before anything else in the transaction reads. SQLite has no
/// row locks and ignores `for update`, and a transaction that reads first and writes later is canceled when another
/// wrote in between. A write that changes nothing takes the database's lock first; for a meeting not yet there, `0`
/// matches no row and still takes it.
pub(crate) async fn lock_on_sqlite(id: MeetingId) -> laravel::Result<()> {
    if db::default_connection()?.driver() == Driver::Sqlite {
        db::table("meetings")
            .filter(col("id").eq(id))
            .update(values! { id: col("id") })
            .await?;
    }
    Ok(())
}

/// Notes that something happened to the meeting `id`, whose row the caller locked: a scheduled meeting without a
/// planned time stays open [`UNTOUCHED_DAYS`](crate::UNTOUCHED_DAYS) from now, and the sweep doesn't take the room of
/// a huddle or a call someone just joined for closed.
pub(crate) async fn touched(id: MeetingId) -> laravel::Result<()> {
    db::table("meetings")
        .filter(col("id").eq(id))
        .update(values! { last_activity_at: now()? })
        .await
        .map(drop)
}

/// `409` once the meeting is over: it ended, ran past its time by itself, or missed its time without starting.
pub(crate) fn still_running(meeting: &MeetingRow) -> laravel::Result<()> {
    if meeting.is_over(now()?) {
        return Err(not_now(MEETING_ENDED));
    }
    Ok(())
}

/// Now, cut to what the database keeps, so that a time written and read back compares equal.
pub(crate) fn now() -> laravel::Result<Timestamp> {
    let precision = db::default_connection()?.configuration().time_precision.min(9);
    let step = 10_i128.pow(9 - u32::from(precision));
    let nanos = laravel::now().timestamp().as_nanosecond();
    Ok(Timestamp::from_nanosecond(nanos - nanos.rem_euclid(step))?)
}
