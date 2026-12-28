//! A meeting, who takes part in it, and the values that name them.

use std::fmt;
use std::str::FromStr;

use laravel::time::Timestamp;
use laravel::{Enum, Newtype};
use laravel_rust_chat::{Context, ConversationId, Member};
use serde::{Deserialize, Serialize, Serializer};

use crate::messages::MEMBER_INVALID;

/// The key of a meeting.
///
/// ```
/// use laravel_rust_meetings::MeetingId;
///
/// assert_eq!(MeetingId::new(7).get(), 7);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct MeetingId(i64);

impl MeetingId {
    /// The key `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for MeetingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The key of a guest of a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct GuestId(i64);

impl GuestId {
    /// The key `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for GuestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What kind of meeting it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingKind"))]
pub enum MeetingKind {
    /// A huddle, started in a conversation of the chat: its members may join while it runs.
    Instant,
    /// Planned with a title, a time and its participants.
    Scheduled,
    /// A call of one person or agent to another, which rings until it is answered or missed.
    Call,
}

/// What someone may do in a meeting, besides joining it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRole"))]
pub enum Role {
    /// Invites and takes out participants, lets guests in, ends the meeting, and moderates the room.
    Host,
    /// Takes part.
    Member,
}

/// Where a call stands for whom it rings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingCallState"))]
pub enum CallState {
    /// It rings.
    Ringing,
    /// They took it.
    Accepted,
    /// They turned it down.
    Declined,
    /// Nobody took it in time, or the caller hung up before.
    Missed,
}

/// Who is in a meeting's room: a member of the application, a person or an AI agent, or a guest without an account.
///
/// In the media server's room it is named as text: `p:12` and `a:3` as the chat writes a member, `g:7` for a guest. A
/// guest can never pass for a person, and the media server's events name the participant without a name to compare.
///
/// ```
/// use laravel_rust_chat::Member;
/// use laravel_rust_meetings::{Attendee, GuestId};
///
/// assert_eq!(Attendee::Member(Member::Person(12)).to_string(), "p:12");
/// assert_eq!("g:7".parse(), Ok(Attendee::Guest(GuestId::new(7))));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Attendee {
    /// A person or an AI agent of the application.
    Member(Member),
    /// A guest who came by a link.
    Guest(GuestId),
}

impl fmt::Display for Attendee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Member(member) => member.fmt(f),
            Self::Guest(guest) => write!(f, "g:{guest}"),
        }
    }
}

impl FromStr for Attendee {
    type Err = AttendeeInvalid;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(key) = text.strip_prefix("g:") {
            return match key.parse::<i64>() {
                Ok(id) if id > 0 && key == id.to_string() => Ok(Self::Guest(GuestId(id))),
                _ => Err(AttendeeInvalid),
            };
        }
        text.parse::<Member>().ok().map(Self::Member).ok_or(AttendeeInvalid)
    }
}

impl Serialize for Attendee {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Text that names no attendee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AttendeeInvalid;

impl fmt::Display for AttendeeInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MEMBER_INVALID)
    }
}

impl std::error::Error for AttendeeInvalid {}

/// A meeting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "Meeting"))]
pub struct Meeting {
    /// The meeting's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: MeetingId,
    /// What kind of meeting it is.
    pub kind: MeetingKind,
    /// A scheduled meeting's title.
    pub title: Option<String>,
    /// The meeting's conversation in the chat: the one a huddle runs in, a group of its participants for a scheduled
    /// meeting or a call.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub conversation_id: Option<ConversationId>,
    /// The record of the application a scheduled meeting belongs to.
    pub context: Option<Context>,
    /// When a scheduled meeting is planned to start.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub starts_at: Option<Timestamp>,
    /// When a scheduled meeting is planned to end.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub ends_at: Option<Timestamp>,
    /// When the first participant joined.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub started_at: Option<Timestamp>,
    /// When it ended: nobody joins it any more.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub ended_at: Option<Timestamp>,
    /// Whether a host may hand out guest links.
    pub allows_guests: bool,
    /// Whether it may be recorded, with everyone's own consent: by a host, a call or a huddle by whoever may record.
    pub allows_recording: bool,
    /// Who created it.
    pub created_by: Member,
    /// When it was created.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub created_at: Timestamp,
}

impl Meeting {
    /// Whether it has ended.
    #[must_use]
    pub const fn has_ended(&self) -> bool {
        self.ended_at.is_some()
    }
}

/// A person or an agent who takes part in a meeting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingParticipant"))]
pub struct Participant {
    /// Who.
    pub member: Member,
    /// What they may do.
    pub role: Role,
    /// Where the call stands for them, in a call.
    pub call_state: Option<CallState>,
    /// When they were invited.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub invited_at: Timestamp,
    /// When they first joined the room, as the media server said.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub joined_at: Option<Timestamp>,
    /// When they last left the room.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub left_at: Option<Timestamp>,
    /// Whether they are in the room now.
    pub is_present: bool,
}

/// Where a guest stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingGuestState"))]
pub enum GuestState {
    /// They wait for a host to let them in.
    Waiting,
    /// A host let them in: they get a token to join.
    Admitted,
    /// A host turned them away.
    TurnedAway,
    /// The meeting has ended.
    Ended,
}

/// A guest of a meeting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingGuest"))]
pub struct Guest {
    /// The guest's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: GuestId,
    /// The name they gave.
    pub name: String,
    /// Where they stand.
    pub state: GuestState,
    /// When they agreed that their name, sound and picture are shared, having read the privacy notice if there is one.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub consent_at: Timestamp,
    /// When they asked to join.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub arrived_at: Timestamp,
    /// When they first joined the room.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub joined_at: Option<Timestamp>,
    /// Whether they are in the room now.
    pub is_present: bool,
}
