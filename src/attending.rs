//! Taking part in a meeting: joining its room, answering a call, inviting and taking out participants, ending it.

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::ser::{Serialize, SerializeStruct, Serializer};

use crate::creating::{add_participant, others};
use crate::events::{CallAnswered, HostReplaced, Invited, MeetingEnded, ParticipantRemoved};
use crate::jobs::{EndScheduled, NoteMissedCall, TellMediaServer, whole_seconds_until};
use crate::locking::{ATTEMPTS, locked, now, still_running, touched};
use crate::media::{Grants, JoinToken, Media, RoomName};
use crate::messages::{CALL_DECLINED, CALL_NOT_RINGING, LAST_HOST, ONLY_HOSTS};
use crate::recordings;
use crate::refused::{not_now, refused};
use crate::rows::{MeetingRow, ParticipantRow, is_member};
use crate::{Attendee, CallState, Meeting, MeetingAbility, MeetingAccount, MeetingId, MeetingKind, Role};

/// How long a join token lets its attendee in: long enough to connect, and no longer.
///
/// The media server checks it only when someone connects and keeps a connection open on its own tokens; a token kept
/// after its attendee was taken out or turned away, or after the meeting ended, soon lets nobody in.
pub const JOIN_TOKEN_SECONDS: i64 = 60;

/// What joining answers: the media server's address and a token for the room.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Joined {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who joins, as the room names them.
    pub attendee: Attendee,
    /// The address and the token, which [`JoinToken::expose`] reads.
    pub token: JoinToken,
}

impl Serialize for Joined {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut joined = serializer.serialize_struct("Joined", 5)?;
        joined.serialize_field("meeting_id", &self.meeting_id)?;
        joined.serialize_field("attendee", &self.attendee)?;
        joined.serialize_field("url", &self.token.url)?;
        joined.serialize_field("token", self.token.expose())?;
        joined.serialize_field("expires_at", &self.token.expires_at)?;
        joined.end()
    }
}

/// How a call is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CallAnswer {
    /// Take the call.
    Accept,
    /// Turn it down.
    Decline,
}

/// A token for `account` to join the meeting `id`, which they take part in, as their place in it allows. A huddle
/// lets in every member of its conversation; joining a call that rings for them accepts it.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `account` doesn't take part in it.
/// - [`NotNow`](crate::NotNow) (`409`) once the meeting has ended, and [`Refused`](crate::Refused) (`403`) for a call
///   they declined.
/// - The media server's or the database's error.
pub async fn join(id: MeetingId, account: &impl MeetingAccount) -> laravel::Result<Joined> {
    let member = account.member();
    let meeting = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        still_running(&meeting)?;
        let participant = match participant(id, member).await? {
            Some(participant) => participant,
            None => joining_huddle(&meeting, member).await?.or_abort(404)?,
        };
        match participant.call_state {
            Some(CallState::Declined) => return Err(refused(CALL_DECLINED)),
            Some(CallState::Ringing) => answered(&meeting, &participant, CallState::Accepted).await?,
            _ => {}
        }
        let now = now()?;
        let starts = meeting.started_at.is_none();
        let joined = if starts {
            values! { started_at: now, last_activity_at: now }
        } else {
            values! { last_activity_at: now }
        };
        db::table("meetings").filter(col("id").eq(id)).update(joined).await?;
        if starts && let Some(at) = meeting.ends_by_itself(now) {
            EndScheduled::of(id)
                .dispatch()
                .delay(whole_seconds_until(at, now))
                .await?;
        }
        Ok(meeting)
    })
    .await?;
    let media = laravel::resolve::<Media>().await?;
    let room = meeting.room();
    open_after_commit(&media, &room).await?;
    let attendee = Attendee::Member(member);
    Ok(Joined {
        meeting_id: id,
        attendee,
        token: media
            .join_token(&room, attendee, &account.display_name(), &Grants::for_participant())
            .await?,
    })
}

/// Opens `room` on the media server once the transaction around the join commits, and at once outside of one: an MCP
/// tool runs in a transaction that holds the meeting's lock until it ends, and the media server may take seconds to
/// answer. Every join opens it, which changes nothing for a room that is open: a media server that doesn't open rooms
/// by itself (LiveKit's `room.auto_create: false`) then lets nobody in with an old token once a room closed, and a
/// first opening that failed is made up for. A media server that can't be reached is reported, not the join's
/// failure.
async fn open_after_commit(media: &Media, room: &RoomName) -> laravel::Result<()> {
    let (media, room) = (media.clone(), room.clone());
    db::after_commit(async move || {
        if let Err(error) = media.open_room(&room).await {
            laravel::report(error);
        }
        Ok(())
    })
    .await
}

/// Accepts or declines a call that rings for `member`. Declining a call to one person ends it.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `member` doesn't take part in it.
/// - [`NotNow`](crate::NotNow) (`409`) when the call doesn't ring for them any more.
/// - The database's error.
pub async fn answer_call(id: MeetingId, member: Member, answer: CallAnswer) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        let participant = participant(id, member).await?.or_abort(404)?;
        if meeting.ended_at.is_some() || participant.call_state != Some(CallState::Ringing) {
            return Err(not_now(CALL_NOT_RINGING));
        }
        let state = match answer {
            CallAnswer::Accept => CallState::Accepted,
            CallAnswer::Decline => CallState::Declined,
        };
        answered(&meeting, &participant, state).await?;
        if state == CallState::Declined && meeting.kind == MeetingKind::Call {
            end_now(&meeting, Ending::By(member)).await?;
        }
        Ok(())
    })
    .await
}

/// Invites `members` to the meeting `id`, as `by`, who hosts it; who takes part already stays as they are.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it, [`NotNow`](crate::NotNow) (`409`) once it ended.
/// - A validation error (`422`) under `members` for more than [`MAX_INVITED_AT_ONCE`](crate::MAX_INVITED_AT_ONCE).
/// - The database's error.
pub async fn invite(id: MeetingId, by: &impl MeetingAccount, members: &[Member]) -> laravel::Result<Vec<Member>> {
    let by_member = by.member();
    let members = others(by_member, members, "members")?;
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        still_running(&meeting)?;
        let now = now()?;
        let mut added = Vec::new();
        for member in &members {
            if participant(id, *member).await?.is_none() {
                add_participant(id, *member, Role::Member, None, now).await?;
                added.push(*member);
            }
        }
        if let Some(conversation) = meeting.conversation_id
            && meeting.kind != MeetingKind::Instant
        {
            crate::conversation::invited(conversation, by_member, &added).await?;
        }
        if !added.is_empty() {
            touched(id).await?;
            Invited {
                meeting: meeting.into_meeting()?,
                by: by_member,
                recipients: added.clone(),
            }
            .dispatch()
            .await?;
        }
        Ok(added)
    }))
    .await
}

/// Takes `member` out of the meeting `id`, as `by`: a host takes out anyone, a participant leaves.
///
/// The media server takes them out of the room, too. A call that leaves one person alone in it ends, also while it
/// rings.
///
/// # Errors
///
/// - `404` when the meeting isn't there, or `by` or `member` don't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` takes out someone else without hosting the meeting, or would take
///   out its last host.
/// - The database's error.
pub async fn remove(id: MeetingId, by: &impl MeetingAccount, member: Member) -> laravel::Result<()> {
    let by_member = by.member();
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        let own = participant(id, by_member).await?.or_abort(404)?;
        if member != by_member {
            hosting(&meeting, by).await?;
        }
        let removed = if member == by_member {
            own
        } else {
            participant(id, member).await?.or_abort(404)?
        };
        if removed.role == Role::Host
            && meeting.ended_at.is_none()
            && hosts(id).await? == 1
            && participants(id).await? > 1
        {
            return Err(refused(LAST_HOST));
        }
        take_out(&meeting, &removed, by_member).await?;
        touched(id).await?;
        if let Some(conversation) = meeting.conversation_id
            && meeting.kind != MeetingKind::Instant
        {
            crate::conversation::removed(conversation, by_member, member).await?;
        }
        if meeting.ended_at.is_none() && leaves_nobody_to_call(&meeting, &members_of(id).await?) {
            end_now(&meeting, Ending::By(by_member)).await?;
        }
        Ok(())
    }))
    .await
}

/// Whether `meeting` is a call in which `left`, who still take part in it, have nobody to talk to.
pub(crate) fn leaves_nobody_to_call(meeting: &MeetingRow, left: &[Member]) -> bool {
    meeting.kind == MeetingKind::Call && left.len() <= 1
}

/// Whether `meeting`, which runs, is over because only `admitted` of those who take part may be in it: nobody, or in a
/// call nobody to talk to.
pub(crate) fn nobody_to_meet(meeting: &MeetingRow, admitted: &[Member]) -> bool {
    admitted.is_empty() || leaves_nobody_to_call(meeting, admitted)
}

/// Takes the participant `removed` out of `meeting`, whose row the caller locked, and out of its room.
pub(crate) async fn take_out(meeting: &MeetingRow, removed: &ParticipantRow, by: Member) -> laravel::Result<()> {
    let recipients = members_of(meeting.id).await?;
    db::table("meeting_participants")
        .filter(col("id").eq(removed.id))
        .delete()
        .await?;
    ParticipantRemoved {
        meeting_id: meeting.id,
        member: removed.member(),
        by,
        recipients,
    }
    .dispatch()
    .await?;
    TellMediaServer::remove(meeting.room(), Attendee::Member(removed.member()))
        .dispatch()
        .await?;
    recordings::sync_if_running(meeting.id).await
}

/// Ends the meeting `id` for everyone, as `by`, who hosts it: nobody joins it any more, and the media server closes its
/// room. Ending it again changes nothing.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it.
/// - The database's error.
pub async fn end(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        // A caller may hang up a call they host by their place in it; the check is the same.
        hosting(&meeting, by).await?;
        if meeting.ended_at.is_some() {
            return Ok(());
        }
        end_now(&meeting, Ending::By(by_member)).await
    })
    .await
}

/// Hangs up the call `id` for `by`, as leaving its room does: a call between two ends for both, whoever of them hangs
/// up, and who hangs up while it rings for them declines it.
///
/// Answers whether the meeting is over now. A call more people take part in goes on without a change, as does any other
/// meeting: who leaves its room may come back.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - The database's error.
pub async fn hang_up(id: MeetingId, by: Member) -> laravel::Result<bool> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        let own = participant(id, by).await?.or_abort(404)?;
        if meeting.ended_at.is_some() {
            return Ok(true);
        }
        if meeting.kind != MeetingKind::Call || participants(id).await? > 2 {
            return Ok(false);
        }
        if own.call_state == Some(CallState::Ringing) {
            answered(&meeting, &own, CallState::Declined).await?;
        }
        end_now(&meeting, Ending::By(by)).await?;
        Ok(true)
    })
    .await
}

/// Lets `member` take part in the huddle `id`, which runs in a conversation they are a member of; they keep their place
/// when they took part already.
pub(crate) async fn take_part_in_huddle(id: MeetingId, member: Member) -> laravel::Result<Meeting> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        if participant(id, member).await?.is_none() {
            joining_huddle(&meeting, member).await?.or_abort(404)?;
        }
        meeting.into_meeting()
    })
    .await
}

/// Why a meeting ends.
#[derive(Clone, Copy)]
pub(crate) enum Ending {
    /// A participant ended it, or declined or hung up the call.
    By(Member),
    /// Its call rang out.
    RangOut,
    /// Whoever could still be in it may not be in meetings any more.
    NobodyLeft,
    /// The media server closed its room.
    RoomClosed,
    /// A scheduled meeting's time is over.
    TimeOver,
    /// A scheduled meeting that never started missed its time, at the moment it holds: it ends then, and its room was
    /// never opened.
    Missed(Timestamp),
}

/// Writes that nobody is in the room of the meeting `id` any more, as of `now`.
pub(crate) async fn nobody_present(id: MeetingId, now: Timestamp) -> laravel::Result<()> {
    for table in ["meeting_participants", "meeting_guests"] {
        db::table(table)
            .filter(col("meeting_id").eq(id))
            .filter(col("is_present").eq(true))
            .update(values! { is_present: false, left_at: now })
            .await?;
    }
    Ok(())
}

/// Ends `meeting` now, or when it missed its time: calls that still ring are missed, and its room closes unless the
/// media server closed it or never opened it.
pub(crate) async fn end_now(meeting: &MeetingRow, ending: Ending) -> laravel::Result<()> {
    let now = now()?;
    let ended_at = match ending {
        Ending::Missed(at) => at,
        Ending::By(_) | Ending::RangOut | Ending::NobodyLeft | Ending::RoomClosed | Ending::TimeOver => now,
    };
    db::table("meetings")
        .filter(col("id").eq(meeting.id))
        .update(values! { ended_at: ended_at, running_key: None::<i64>, updated_at: now })
        .await?;
    nobody_present(meeting.id, now).await?;
    let by = match ending {
        Ending::By(member) => Some(member),
        Ending::RangOut | Ending::NobodyLeft | Ending::RoomClosed | Ending::TimeOver | Ending::Missed(_) => None,
    };
    recordings::end_running(meeting.id, by).await?;
    for participant in &participant_rows_ringing(meeting.id).await? {
        answered(meeting, participant, CallState::Missed).await?;
    }
    MeetingEnded {
        meeting_id: meeting.id,
        by,
        recipients: members_of(meeting.id).await?,
    }
    .dispatch()
    .await?;
    match ending {
        Ending::By(_) | Ending::RangOut | Ending::NobodyLeft | Ending::TimeOver => {
            TellMediaServer::close(meeting.room()).dispatch().await.map(drop)
        }
        Ending::RoomClosed | Ending::Missed(_) => Ok(()),
    }
}

/// Writes how `participant` answered the call, and tells the caller and the callee.
pub(crate) async fn answered(
    meeting: &MeetingRow,
    participant: &ParticipantRow,
    state: CallState,
) -> laravel::Result<()> {
    db::table("meeting_participants")
        .filter(col("id").eq(participant.id))
        .update(values! { call_state: state, is_unseen: state == CallState::Missed })
        .await?;
    let callers = hosts_of(meeting.id).await?;
    let callee = participant.member();
    // Whom it rings for may host the call since its caller is out.
    let rang_by = callers.iter().find(|host| **host != callee);
    if let (CallState::Missed, Some(by @ Member::Person(_)), Member::Person(_)) = (state, rang_by, callee) {
        NoteMissedCall::of(meeting.id, *by, callee).dispatch().await?;
    }
    let mut recipients = callers;
    if !recipients.contains(&callee) {
        recipients.push(callee);
    }
    CallAnswered {
        meeting_id: meeting.id,
        callee,
        state,
        recipients,
    }
    .dispatch()
    .await
}

/// `by`'s place in `meeting`, which they host, or moderate as someone who [may](MeetingAbility::Moderate): `404` when
/// they don't take part in it, [`Refused`](crate::Refused) when they neither host nor moderate.
pub(crate) async fn hosting(meeting: &MeetingRow, by: &impl MeetingAccount) -> laravel::Result<ParticipantRow> {
    let own = participant(meeting.id, by.member()).await?.or_abort(404)?;
    if own.role == Role::Host || by.may(MeetingAbility::Moderate).await? {
        return Ok(own);
    }
    Err(refused(ONLY_HOSTS))
}

/// `member`'s place in the meeting `id`, when they take part in it.
pub(crate) async fn participant(id: MeetingId, member: Member) -> laravel::Result<Option<ParticipantRow>> {
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(is_member(member, "member")?)
        .first()
        .await
}

/// The participants of the meeting `id` for whom its call still rings.
pub(crate) async fn participant_rows_ringing(id: MeetingId) -> laravel::Result<Vec<ParticipantRow>> {
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(col("call_state").eq(CallState::Ringing))
        .get()
        .await
}

/// The places in the meeting `id`, by when their members were invited.
pub(crate) async fn participant_rows(id: MeetingId) -> laravel::Result<Vec<ParticipantRow>> {
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .order_by(col("id").asc())
        .get()
        .await
}

/// The participants of the meeting `id`, by when they were invited.
pub(crate) async fn members_of(id: MeetingId) -> laravel::Result<Vec<Member>> {
    let rows = participant_rows(id).await?;
    Ok(rows.iter().map(ParticipantRow::member).collect())
}

/// The hosts of the meeting `id`.
pub(crate) async fn hosts_of(id: MeetingId) -> laravel::Result<Vec<Member>> {
    let rows: Vec<ParticipantRow> = db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(col("role").eq(Role::Host))
        .order_by(col("id").asc())
        .get()
        .await?;
    Ok(rows.iter().map(ParticipantRow::member).collect())
}

/// Gives `meeting`, whose row the caller locked, someone who can host it once `gone` is out, unless one of `able` hosts
/// it already: the first person of them, by when they were invited, or an agent where there is no person. A host who
/// isn't among them stays the host they are, for when they come back.
pub(crate) async fn keep_hosted(meeting: &MeetingRow, gone: Member, able: &[Member]) -> laravel::Result<()> {
    let Some(heir) = first_to_host(able) else {
        return Ok(());
    };
    if hosts_of(meeting.id).await?.iter().any(|host| able.contains(host)) {
        return Ok(());
    }
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(meeting.id))
        .filter(is_member(heir, "member")?)
        .update(values! { role: Role::Host })
        .await?;
    HostReplaced {
        meeting_id: meeting.id,
        before: gone,
        after: heir,
    }
    .dispatch()
    .await
}

/// Who of `members`, by when they were invited, hosts next: the first person, or the first agent without one.
fn first_to_host(members: &[Member]) -> Option<Member> {
    members
        .iter()
        .find(|member| matches!(member, Member::Person(_)))
        .or(members.first())
        .copied()
}

async fn hosts(id: MeetingId) -> laravel::Result<u64> {
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(col("role").eq(Role::Host))
        .count()
        .await
}

async fn participants(id: MeetingId) -> laravel::Result<u64> {
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .count()
        .await
}

/// The place `member` takes in a running huddle of a conversation they are a member of; none for another meeting, or
/// someone who isn't a member of its conversation.
async fn joining_huddle(meeting: &MeetingRow, member: Member) -> laravel::Result<Option<ParticipantRow>> {
    let Some(conversation) = meeting.conversation_id.filter(|_| meeting.kind == MeetingKind::Instant) else {
        return Ok(None);
    };
    match laravel_rust_chat::membership_of(conversation, member).await {
        Ok(_) => {}
        Err(error) if error.status() == StatusCode::NOT_FOUND => return Ok(None),
        Err(error) => return Err(error),
    }
    add_participant(meeting.id, member, Role::Member, None, now()?).await?;
    participant(meeting.id, member).await
}
