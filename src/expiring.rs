//! Forgetting a meeting once its time is up: its guests, when everyone came and left, what they consented to, and the
//! meeting itself.

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;

use crate::MeetingId;
use crate::events::{AttendanceExpired, MeetingDeleted};
use crate::locking::{ATTEMPTS, locked_if_there, now};
use crate::storing::RetentionDays;

/// How long a meeting is kept after it ended, as the application chose: a year unless it chose otherwise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MeetingRetention(pub(crate) RetentionDays);

impl Default for MeetingRetention {
    fn default() -> Self {
        Self(RetentionDays::YEAR)
    }
}

/// How many meetings the daily prune looks at per query.
const PRUNED_AT_ONCE: u64 = 100;

/// Forgets every meeting whose time is up, once a day.
///
/// The time of a meeting that is over and that nobody takes part in any more is up at once: nobody who took part
/// is left to listen to or read what is kept of it. Until it goes, whoever may manage recordings still can.
///
/// - Its guests, their names included, and when anyone came into its room and left go when its time is up
///   ([`AttendanceExpired`]).
/// - The meeting itself goes with whoever took part and every consent and answer, once its time is up and none of its
///   recordings and transcripts is left: a consent stays as the proof of what was kept, for as long as that is kept
///   ([`MeetingDeleted`], with `expired`).
///
/// The log hears only the meeting's key.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct PruneMeetings;

#[job(name = "meetings.prune_meetings", tries = 3, backoff = [1.minutes(), 10.minutes()])]
impl PruneMeetings {
    async fn handle(self, retention: Inject<MeetingRetention>) -> laravel::Result<()> {
        // In hours: a timestamp has no calendar days.
        let due = now()? - (i64::from(retention.0.get()) * 24).hours();
        // A meeting that keeps its recordings stays, and is passed by.
        let mut after = MeetingId::new(0);
        loop {
            let meetings: Vec<MeetingId> = db::table("meetings")
                .filter(col("ended_at").lt(due) | col("id").is_in(abandoned()))
                .filter(col("id").gt(after))
                .order_by(col("id").asc())
                .limit(PRUNED_AT_ONCE)
                .pluck("id")
                .await?;
            let Some(last) = meetings.last() else {
                return Ok(());
            };
            after = *last;
            for id in meetings {
                db::transaction_with_attempts(ATTEMPTS, async move |_| expire(id, due).await).await?;
            }
        }
    }
}

async fn expire(id: MeetingId, due: Timestamp) -> laravel::Result<()> {
    let Some(meeting) = locked_if_there(id).await? else {
        return Ok(());
    };
    let expired = meeting.ended_at.is_some_and(|ended| ended < due);
    if !expired && !is_abandoned(id).await? {
        return Ok(());
    }
    if keeps_records(id).await? {
        forget_attendance(id).await
    } else {
        db::table("meetings").filter(col("id").eq(id)).delete().await?;
        MeetingDeleted {
            meeting_id: id,
            expired,
        }
        .dispatch()
        .await
    }
}

/// The meetings that are over and that nobody takes part in any more, such as when the account of the last one who did
/// is gone: what is kept of them goes at the next prune, not when its time is up.
pub(crate) fn abandoned() -> db::Builder {
    db::table("meetings")
        .select(["id"])
        .filter(col("ended_at").is_not_null())
        .filter(col("id").is_not_in(db::table("meeting_participants").select(["meeting_id"])))
}

async fn is_abandoned(id: MeetingId) -> laravel::Result<bool> {
    abandoned().filter(col("id").eq(id)).exists().await
}

/// Whether a recording or a transcript of the meeting `id` is still kept, and with it the consents it was made with.
async fn keeps_records(id: MeetingId) -> laravel::Result<bool> {
    Ok(db::table("meeting_recordings")
        .filter(col("meeting_id").eq(id))
        .exists()
        .await?
        || db::table("meeting_transcripts")
            .filter(col("meeting_id").eq(id))
            .exists()
            .await?)
}

/// Deletes the guests of the meeting `id` and when its participants came and left; who took part stays, as who may
/// listen to and read what is kept.
async fn forget_attendance(id: MeetingId) -> laravel::Result<()> {
    let guests = db::table("meeting_guests")
        .filter(col("meeting_id").eq(id))
        .delete()
        .await?;
    let times = db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(col("joined_at").is_not_null() | col("left_at").is_not_null())
        .update(values! { joined_at: None::<Timestamp>, left_at: None::<Timestamp> })
        .await?;
    if guests + times > 0 {
        AttendanceExpired { meeting_id: id }.dispatch().await?;
    }
    Ok(())
}
