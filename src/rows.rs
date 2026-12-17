//! The rows of the package's tables as they are read, and the values made of them.

use laravel::Enum;
use laravel::db::{Condition, FromRow, col};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Context, ConversationId, Member};
use serde::{Deserialize, Serialize};

use crate::jobs::KEPT_OPEN_MINUTES;
use crate::listing::UNSTARTED_OPEN_HOURS;
use crate::media::RoomName;
use crate::{CallState, Guest, GuestId, GuestState, Meeting, MeetingId, MeetingKind, Participant, Role};

/// How a member is kept in the columns `{prefix}_kind` and `{prefix}_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MemberKind {
    Person,
    Agent,
}

/// The kind and key `member` is kept as; an error for a kind of member the package doesn't know yet.
pub(crate) fn columns_of(member: Member) -> laravel::Result<(MemberKind, i64)> {
    match member {
        Member::Person(id) => Ok((MemberKind::Person, id)),
        Member::Agent(id) => Ok((MemberKind::Agent, id)),
        _ => Err(laravel::Error::msg(format!("meetings don't know the member {member}"))),
    }
}

/// The member the columns hold.
pub(crate) const fn member_from(kind: MemberKind, id: i64) -> Member {
    match kind {
        MemberKind::Person => Member::Person(id),
        MemberKind::Agent => Member::Agent(id),
    }
}

/// The condition that the columns `{prefix}_kind` and `{prefix}_id` hold `member`.
pub(crate) fn is_member(member: Member, prefix: &str) -> laravel::Result<Condition> {
    let (kind, id) = columns_of(member)?;
    Ok(col(format!("{prefix}_kind")).eq(kind) & col(format!("{prefix}_id")).eq(id))
}

#[derive(Debug, FromRow)]
pub(crate) struct MeetingRow {
    pub(crate) id: MeetingId,
    pub(crate) kind: MeetingKind,
    title: Option<String>,
    room_name: String,
    pub(crate) conversation_id: Option<ConversationId>,
    context_kind: Option<String>,
    context_id: Option<i64>,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
    pub(crate) started_at: Option<Timestamp>,
    pub(crate) ended_at: Option<Timestamp>,
    pub(crate) allows_guests: bool,
    pub(crate) allows_recording: bool,
    created_by_kind: MemberKind,
    created_by_id: i64,
    created_at: Timestamp,
}

impl MeetingRow {
    pub(crate) fn room(&self) -> RoomName {
        RoomName::named(self.room_name.clone())
    }

    /// When a scheduled meeting that started at `started` ends by itself: [`KEPT_OPEN_MINUTES`] past its planned end, or
    /// a day after its planned start without one, and never before it ran [`KEPT_OPEN_MINUTES`]. Other meetings end
    /// with their room.
    pub(crate) fn ends_by_itself(&self, started: Timestamp) -> Option<Timestamp> {
        if self.kind != MeetingKind::Scheduled {
            return None;
        }
        let planned = match (self.ends_at, self.starts_at) {
            (Some(ends_at), _) => ends_at + KEPT_OPEN_MINUTES.minutes(),
            (None, Some(starts_at)) => starts_at + UNSTARTED_OPEN_HOURS.hours(),
            (None, None) => started + UNSTARTED_OPEN_HOURS.hours(),
        };
        Some(planned.max(started + KEPT_OPEN_MINUTES.minutes()))
    }

    pub(crate) fn into_meeting(self) -> laravel::Result<Meeting> {
        let context = match (&self.context_kind, self.context_id) {
            (Some(kind), Some(id)) => Some(
                Context::new(kind, id)
                    .map_err(|error| laravel::Error::msg(format!("a stored context no longer reads: {error}")))?,
            ),
            _ => None,
        };
        Ok(Meeting {
            id: self.id,
            kind: self.kind,
            title: self.title,
            conversation_id: self.conversation_id,
            context,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            started_at: self.started_at,
            ended_at: self.ended_at,
            allows_guests: self.allows_guests,
            allows_recording: self.allows_recording,
            created_by: member_from(self.created_by_kind, self.created_by_id),
            created_at: self.created_at,
        })
    }
}

#[derive(Debug, FromRow)]
pub(crate) struct ParticipantRow {
    pub(crate) id: i64,
    member_kind: MemberKind,
    member_id: i64,
    pub(crate) role: Role,
    pub(crate) call_state: Option<CallState>,
    invited_at: Timestamp,
    joined_at: Option<Timestamp>,
    left_at: Option<Timestamp>,
    is_present: bool,
}

impl ParticipantRow {
    pub(crate) const fn member(&self) -> Member {
        member_from(self.member_kind, self.member_id)
    }

    pub(crate) const fn into_participant(self) -> Participant {
        Participant {
            member: self.member(),
            role: self.role,
            call_state: self.call_state,
            invited_at: self.invited_at,
            joined_at: self.joined_at,
            left_at: self.left_at,
            is_present: self.is_present,
        }
    }
}

#[derive(Debug, FromRow)]
pub(crate) struct GuestRow {
    pub(crate) id: GuestId,
    name: String,
    consent_at: Timestamp,
    arrived_at: Timestamp,
    pub(crate) admitted_at: Option<Timestamp>,
    pub(crate) turned_away_at: Option<Timestamp>,
    joined_at: Option<Timestamp>,
    is_present: bool,
}

impl GuestRow {
    pub(crate) const fn state(&self, meeting: &MeetingRow) -> GuestState {
        if meeting.ended_at.is_some() {
            GuestState::Ended
        } else if self.turned_away_at.is_some() {
            GuestState::TurnedAway
        } else if self.admitted_at.is_some() {
            GuestState::Admitted
        } else {
            GuestState::Waiting
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn into_guest(self, meeting: &MeetingRow) -> Guest {
        Guest {
            id: self.id,
            state: self.state(meeting),
            name: self.name,
            consent_at: self.consent_at,
            arrived_at: self.arrived_at,
            joined_at: self.joined_at,
            is_present: self.is_present,
        }
    }
}
