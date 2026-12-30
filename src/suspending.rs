//! Suspending a member whose account the application switched off: they leave every room and get into none, and
//! everything kept of them stays for when they come back.

use laravel::db::{self, col, values};
use laravel::queue::{Queueable, job};
use laravel_rust_chat::Member;

use crate::attending::{Ending, answered, end_now, keep_hosted, leaves_nobody_to_call, members_of, participant};
use crate::jobs::TellMediaServer;
use crate::locking::{ATTEMPTS, locked_if_there, now};
use crate::rows::{MeetingRow, ParticipantRow, columns_of, is_member};
use crate::{Attendee, CallState, MeetingId, MeetingKind, recordings, reports};

/// Suspends `member`, whose account the application switches off: for the transaction that does, so that neither
/// happens without the other.
///
/// ```ignore
/// laravel_rust_meetings::suspend(Member::Person(user.id)).await?;
/// ```
///
/// - From then on they [`join`](crate::join) no meeting, and the media server takes them out again when they come with
///   a token from before.
/// - The job [`LeaveRooms`] takes them out of the rooms they are in and ends the calls that ring for them. The media
///   server is asked in the queue: one that can't be reached doesn't hold up switching the account off.
///
/// Nothing of theirs is deleted: they keep their place and role in every meeting, their calls, their consents and what
/// was recorded, unlike with [`ForgetMember`](crate::ForgetMember). Suspending them again changes nothing more.
///
/// # Errors
///
/// The database's or the queue's error.
pub async fn suspend(member: Member) -> laravel::Result<()> {
    let (kind, id) = columns_of(member)?;
    db::table("meeting_suspended_members")
        .insert_or_ignore(values! { member_kind: kind, member_id: id, suspended_at: now()? })
        .await?;
    LeaveRooms::of(member).dispatch().await.map(drop)
}

/// Lets `member` back into their meetings, whose account the application switches on again: the counterpart of
/// [`suspend`], for the same transaction.
///
/// An account that was switched off without [`suspend`], as before the application called it, may still be in a room:
/// it leaves its rooms now, so that nothing from before lasts.
///
/// # Errors
///
/// The database's or the queue's error.
pub async fn reinstate(member: Member) -> laravel::Result<()> {
    if forget(member).await? {
        return Ok(());
    }
    LeaveRooms::of(member).dispatch().await.map(drop)
}

/// Deletes that `member` is suspended, and answers whether they were.
pub(crate) async fn forget(member: Member) -> laravel::Result<bool> {
    let deleted = db::table("meeting_suspended_members")
        .filter(is_member(member, "member")?)
        .delete()
        .await?;
    Ok(deleted > 0)
}

/// Whether `member` is suspended.
pub(crate) async fn is_suspended(member: Member) -> laravel::Result<bool> {
    db::table("meeting_suspended_members")
        .filter(is_member(member, "member")?)
        .exists()
        .await
}

/// Who of the participants of the meeting `id` is suspended.
pub(crate) async fn suspended_in(id: MeetingId) -> laravel::Result<Vec<Member>> {
    let rows: Vec<ParticipantRow> = db::table("meeting_participants as place")
        .join(
            "meeting_suspended_members as suspended",
            col("suspended.member_kind").eq(col("place.member_kind"))
                & col("suspended.member_id").eq(col("place.member_id")),
        )
        .filter(col("place.meeting_id").eq(id))
        .select(["place.*"])
        .get()
        .await?;
    Ok(rows.iter().map(ParticipantRow::member).collect())
}

/// Takes a member out of every meeting that runs, without taking their place in it.
///
/// - A call that rings for them is missed, and one between two ends for both.
/// - They leave the room of any other meeting, which goes on without them. When nobody else can host it, the person
///   invited first hosts it, too ([`HostReplaced`](crate::HostReplaced)); an agent only where there is no person.
/// - A meeting that hasn't begun keeps them invited, and gets another host the same way: nobody could let its guests in,
///   change it or call it off otherwise.
///
/// [`suspend`] and [`reinstate`] dispatch it; an application runs it on its queue worker. Running it again finishes
/// what a run that failed left.
#[derive(Debug, Queueable)]
pub struct LeaveRooms {
    member: Member,
}

impl LeaveRooms {
    /// The job for `member`.
    #[must_use]
    pub const fn of(member: Member) -> Self {
        Self { member }
    }

    /// Whom it takes out.
    #[must_use]
    pub const fn member(&self) -> Member {
        self.member
    }
}

#[job(name = "meetings.leave_rooms", tries = 5, backoff = [5.seconds(), 30.seconds(), 2.minutes()])]
impl LeaveRooms {
    async fn handle(self) -> laravel::Result<()> {
        let mut result = Ok(());
        for id in open_meetings_of(self.member).await? {
            // One meeting that fails keeps them in none of the others.
            result = result.and(leave(id, self.member).await);
        }
        result
    }
}

/// The meetings `member` has a place in that haven't ended.
async fn open_meetings_of(member: Member) -> laravel::Result<Vec<MeetingId>> {
    db::table("meetings")
        .filter(col("ended_at").is_null())
        .filter(
            col("id").is_in(
                db::table("meeting_participants")
                    .filter(is_member(member, "member")?)
                    .select(["meeting_id"]),
            ),
        )
        .order_by(col("id").asc())
        .pluck("id")
        .await
}

async fn leave(id: MeetingId, member: Member) -> laravel::Result<()> {
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let Some(meeting) = locked_if_there(id).await? else {
            return Ok(());
        };
        if meeting.ended_at.is_some() {
            return Ok(());
        }
        let Some(place) = participant(id, member).await? else {
            return Ok(());
        };
        let begun = meeting.kind != MeetingKind::Scheduled || meeting.started_at.is_some();
        if begun {
            leave_running(&meeting, &place).await
        } else {
            keep_hosted(&meeting, member).await
        }
    }))
    .await
}

/// Has the member of `place` leave `meeting`, which runs and whose row the caller locked.
async fn leave_running(meeting: &MeetingRow, place: &ParticipantRow) -> laravel::Result<()> {
    let member = place.member();
    let rings = place.call_state == Some(CallState::Ringing);
    let mut others = members_of(meeting.id).await?;
    others.retain(|other| *other != member);
    if leaves_nobody_to_call(meeting, &others) {
        // The caller learns that nobody answered, as of any call, and not that the account is off.
        let ending = if rings { Ending::RangOut } else { Ending::By(member) };
        return end_now(meeting, ending).await;
    }
    if rings {
        answered(meeting, place, CallState::Missed).await?;
    }
    let attendee = Attendee::Member(member);
    reports::went(meeting.id, attendee).await?;
    TellMediaServer::remove(meeting.room(), attendee).dispatch().await?;
    keep_hosted(meeting, member).await?;
    recordings::sync_if_running(meeting.id).await
}
