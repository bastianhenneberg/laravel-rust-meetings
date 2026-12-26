//! The calls of a member: whom they called, who called them, and which of them they missed and haven't seen.

use laravel::db::{self, FromRow, col, values};
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::Serialize;

use crate::events::MissedCallsSeen;
use crate::listing::PER_PAGE;
use crate::locking::{ATTEMPTS, lock_on_sqlite};
use crate::rows::{MemberKind, is_member, member_from};
use crate::{CallState, MeetingId};

/// Who placed a call, as one of the two sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingCallDirection"))]
pub enum CallDirection {
    /// The other one called.
    Incoming,
    /// The member called.
    Outgoing,
}

/// A call as one of the two sees it in their list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingPlacedCall"))]
pub struct PlacedCall {
    /// The call.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub meeting_id: MeetingId,
    /// Who placed it.
    pub direction: CallDirection,
    /// Whom the member called, or who called them; nobody once they left the call or their account is gone.
    pub other: Option<Member>,
    /// How it went for whom it rang; nothing when that was the other one and they are gone.
    pub outcome: Option<CallState>,
    /// When it was placed.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub called_at: Timestamp,
    /// Whether the member missed it and hasn't seen so yet.
    pub is_unseen: bool,
}

#[derive(FromRow)]
struct PlacedRow {
    meeting_id: MeetingId,
    created_by_kind: MemberKind,
    created_by_id: i64,
    created_at: Timestamp,
    own_state: CallState,
    is_unseen: bool,
    other_kind: Option<MemberKind>,
    other_id: Option<i64>,
    other_state: Option<CallState>,
}

impl PlacedRow {
    fn seen_by(self, member: Member) -> PlacedCall {
        let (direction, outcome) = if member_from(self.created_by_kind, self.created_by_id) == member {
            (CallDirection::Outgoing, self.other_state)
        } else {
            (CallDirection::Incoming, Some(self.own_state))
        };
        PlacedCall {
            meeting_id: self.meeting_id,
            direction,
            other: self
                .other_kind
                .zip(self.other_id)
                .map(|(kind, id)| member_from(kind, id)),
            outcome,
            called_at: self.created_at,
            is_unseen: self.is_unseen,
        }
    }
}

/// A page of `member`'s calls, the newest first, before the call `before` if given: one query.
///
/// Who was invited into a call that ran already neither called nor was called, and finds it among their meetings.
///
/// # Errors
///
/// The database's error.
pub async fn calls_of(member: Member, before: Option<MeetingId>) -> laravel::Result<Vec<PlacedCall>> {
    let mut query = db::table("meeting_participants as own")
        .join("meetings as call", col("call.id").eq(col("own.meeting_id")))
        .left_join(
            "meeting_participants as other",
            col("other.meeting_id").eq(col("own.meeting_id"))
                & col("other.id").ne(col("own.id"))
                & col("other.call_state").is_not_null(),
        )
        .select([
            "own.meeting_id",
            "call.created_by_kind",
            "call.created_by_id",
            "call.created_at",
            "own.call_state as own_state",
            "own.is_unseen",
            "other.member_kind as other_kind",
            "other.member_id as other_id",
            "other.call_state as other_state",
        ])
        .filter(is_member(member, "own.member")?)
        .filter(col("own.call_state").is_not_null());
    if let Some(before) = before {
        query = query.filter(col("own.meeting_id").lt(before));
    }
    let rows: Vec<PlacedRow> = query
        .order_by(col("own.meeting_id").desc())
        .limit(PER_PAGE)
        .get()
        .await?;
    Ok(rows.into_iter().map(|row| row.seen_by(member)).collect())
}

/// How many calls `member` missed and hasn't seen yet, for a counter the application shows on every page: one query.
///
/// A page learns that it changed by [`CallAnswered`](crate::CallAnswered) and [`MissedCallsSeen`].
///
/// # Errors
///
/// The database's error.
pub async fn unseen_missed_calls(member: Member) -> laravel::Result<u64> {
    db::table("meeting_participants")
        .filter(is_member(member, "member")?)
        .filter(col("is_unseen").eq(true))
        .count()
        .await
}

/// Notes that `member` saw which calls they missed. A call that still rings and is missed later counts as unseen again.
///
/// # Errors
///
/// The database's error.
pub async fn see_missed_calls(member: Member) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        lock_on_sqlite(MeetingId::new(0)).await?;
        let seen = db::table("meeting_participants")
            .filter(is_member(member, "member")?)
            .filter(col("is_unseen").eq(true))
            .update(values! { is_unseen: false })
            .await?;
        if seen > 0 {
            MissedCallsSeen { member }.dispatch().await?;
        }
        Ok(())
    })
    .await
}
