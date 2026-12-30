//! Asking the application again who may be in meetings: whoever may no more leaves every room, and a meeting nobody may
//! be in any more ends. Nothing about it is stored, so the application's answer is the only one there is.

use std::collections::BTreeSet;

use laravel::db::{self, col};
use laravel::queue::{self, Queueable, job};
use laravel_rust_chat::Member;

use crate::application::Application;
use crate::attending::{Ending, answered, end_now, keep_hosted, nobody_to_meet, participant_rows};
use crate::jobs::TellMediaServer;
use crate::locking::{ATTEMPTS, locked_if_there};
use crate::rows::{MeetingRow, ParticipantRow, is_member};
use crate::{Attendee, CallState, MeetingId, MeetingKind, Role, recordings, reports};

/// Asks the application who may still be in meetings ([`MeetingDirectory::admitted`](crate::MeetingDirectory::admitted))
/// and takes everyone else out of the rooms: for wherever it takes that away, in the same transaction.
///
/// ```ignore
/// // An account is switched off, or loses the right to use meetings.
/// RecheckRooms::of(Member::Person(user.id)).dispatch().await?;
/// // A role loses the right, or the application switches meetings off.
/// RecheckRooms::everyone().dispatch().await?;
/// ```
///
/// - A call that rings for them is missed. One in which at most one person who may be in meetings is left ends.
/// - They leave the room of any other meeting, which goes on without them. When nobody else can host it, the person
///   invited first hosts it, too ([`HostReplaced`](crate::HostReplaced)); an agent only where there is no person.
/// - A meeting that runs ends once nobody who takes part may be in meetings, and its guests leave with it.
/// - A meeting that hasn't begun keeps them invited, and gets another host the same way: nobody could let its guests in,
///   change it or call it off otherwise.
///
/// Nothing of theirs is deleted: they keep their place and role in every meeting, their calls, their consents and what
/// was recorded, unlike with [`ForgetMember`](crate::ForgetMember). Whoever may be in meetings again joins as before,
/// without another call.
///
/// The job counts what the application answers when it runs, not when it was dispatched: who may again by then stays in
/// the room they are in. Running it again finishes what a run that failed left, and changes nothing otherwise.
#[derive(Debug, Queueable)]
pub struct RecheckRooms {
    member: Option<Member>,
}

impl RecheckRooms {
    /// The job for the meetings `member` takes part in.
    #[must_use]
    pub const fn of(member: Member) -> Self {
        Self { member: Some(member) }
    }

    /// The job for every meeting: how many statements it takes depends on the meetings that are open and on who leaves
    /// a room or a call that rings, not on how many people the change is about.
    #[must_use]
    pub const fn everyone() -> Self {
        Self { member: None }
    }

    /// Whose meetings it looks at; `None` for everyone's.
    #[must_use]
    pub const fn member(&self) -> Option<Member> {
        self.member
    }
}

#[job(name = "meetings.recheck_rooms", tries = 5, backoff = [5.seconds(), 30.seconds(), 2.minutes()])]
impl RecheckRooms {
    async fn handle(self) -> laravel::Result<()> {
        let mut result = Ok(());
        for id in open_meetings_with_someone_barred(self.member).await? {
            // One meeting that fails keeps nobody in the others.
            result = result.and(recheck(id).await);
        }
        result
    }
}

/// The meetings that haven't ended in which `member`, or anyone at all, takes part who may not be in meetings now.
async fn open_meetings_with_someone_barred(member: Option<Member>) -> laravel::Result<BTreeSet<MeetingId>> {
    let mut places = db::table("meeting_participants")
        .filter(col("meeting_id").is_in(db::table("meetings").filter(col("ended_at").is_null()).select(["id"])));
    if let Some(member) = member {
        places = places.filter(is_member(member, "member")?);
    }
    let places: Vec<ParticipantRow> = places.get().await?;
    let mut members: Vec<Member> = places.iter().map(ParticipantRow::member).collect();
    members.sort_unstable();
    members.dedup();
    let admitted = admitted(&members).await?;
    Ok(places
        .iter()
        .filter(|place| !admitted.contains(&place.member()))
        .map(|place| place.meeting_id)
        .collect())
}

/// Those of `members` who may be in meetings now, in their order.
pub(crate) async fn admitted(members: &[Member]) -> laravel::Result<Vec<Member>> {
    laravel::resolve::<Application>().await?.admitted(members).await
}

async fn recheck(id: MeetingId) -> laravel::Result<()> {
    Box::pin(db::transaction_with_attempts(
        ATTEMPTS,
        async move |_| match locked_if_there(id).await? {
            Some(meeting) if meeting.ended_at.is_none() => go_on_without_the_barred(&meeting).await,
            _ => Ok(()),
        },
    ))
    .await
}

/// Has everyone who may not be in meetings leave `meeting`, which hasn't ended and whose row the caller locked.
async fn go_on_without_the_barred(meeting: &MeetingRow) -> laravel::Result<()> {
    let places = participant_rows(meeting.id).await?;
    let members: Vec<Member> = places.iter().map(ParticipantRow::member).collect();
    let admitted = admitted(&members).await?;
    let barred: Vec<&ParticipantRow> = places
        .iter()
        .filter(|place| !admitted.contains(&place.member()))
        .collect();
    if barred.is_empty() {
        return Ok(());
    }
    if meeting.has_begun() {
        if nobody_to_meet(meeting, &admitted) {
            return end_now(meeting, ending_without(meeting, &barred)).await;
        }
        leave(meeting, &barred).await?;
        recordings::sync_if_running(meeting.id).await?;
    }
    match barred.iter().find(|place| place.role == Role::Host) {
        Some(host) => keep_hosted(meeting, host.member(), &admitted).await,
        None => Ok(()),
    }
}

/// How `meeting` ends when `barred` leave it. The others learn of a call one person left that it was hung up or that
/// nobody answered, as of any call, and not why.
fn ending_without(meeting: &MeetingRow, barred: &[&ParticipantRow]) -> Ending {
    match barred {
        [place] if meeting.kind == MeetingKind::Call => match place.call_state {
            Some(CallState::Ringing) => Ending::RangOut,
            _ => Ending::By(place.member()),
        },
        _ => Ending::NobodyLeft,
    }
}

/// Has the members of `places` leave `meeting`, which runs on without them.
///
/// The media server is told about each of them, also about those it never reported in the room: a report can get lost,
/// and they would stay in it.
async fn leave(meeting: &MeetingRow, places: &[&ParticipantRow]) -> laravel::Result<()> {
    for place in places {
        if place.call_state == Some(CallState::Ringing) {
            answered(meeting, place, CallState::Missed).await?;
        }
        if place.is_present {
            reports::went(meeting.id, Attendee::Member(place.member())).await?;
        }
    }
    let removals = places
        .iter()
        .map(|place| TellMediaServer::remove(meeting.room(), Attendee::Member(place.member())));
    queue::bulk(removals).await.map(drop)
}
