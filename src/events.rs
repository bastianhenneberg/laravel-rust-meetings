//! What the package tells the application, and the members' browsers, when a meeting changes.
//!
//! Every event is dispatched in the transaction of its change: listeners and broadcasts wait for the commit, and a
//! rollback drops them. A broadcast goes to the own channel of each member it is for,
//! `private-meetings.members.{kind}.{id}` such as `private-meetings.members.person.12`, which only they may subscribe
//! to. Events without recipients are for the application alone, such as its audit log.

use laravel::broadcast::{Broadcast, Channel};
use laravel::event::Event;
use laravel_rust_chat::{ConversationId, Member, Profiled};

use crate::rows::{MemberKind, columns_of};
use crate::{
    Attendee, CallState, ConsentAnswer, ConsentKind, Guest, GuestId, Meeting, MeetingId, RecordingId, Records,
    TranscriptId,
};

/// A meeting was created: a huddle started, a meeting scheduled, or a call placed, which rings for its callee.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MeetingCreated {
    /// The meeting.
    pub meeting: Meeting,
    /// Who created it.
    pub by: Member,
    /// How the application shows who created it, for a call that rings or a huddle that starts: read only when
    /// someone hears of it.
    pub by_profile: Option<Profiled>,
    /// Who hears of it: its participants but its creator.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// People or agents were invited to a meeting that was there already.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct Invited {
    /// The meeting.
    pub meeting: Meeting,
    /// Who invited them.
    pub by: Member,
    /// Who was invited, each of them hearing of it.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A participant was taken out of a meeting, or left it.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ParticipantRemoved {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who is out.
    pub member: Member,
    /// Who took them out: themselves when they left.
    pub by: Member,
    /// Who hears of it: the participants before the change, the one who is out among them.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A call was answered, or rang out.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct CallAnswered {
    /// The call.
    pub meeting_id: MeetingId,
    /// For whom it rang.
    pub callee: Member,
    /// How it ended for them: accepted, declined or missed.
    pub state: CallState,
    /// Who hears of it: the caller and the callee.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// The chat of a call came into being with its first message.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ChatOpened {
    /// The call.
    pub meeting_id: MeetingId,
    /// Its group in the chat.
    pub conversation_id: ConversationId,
    /// Who wrote the first message.
    pub by: Member,
    /// Who hears of it: its participants but the one who wrote.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A meeting ended.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MeetingEnded {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who ended it; nobody when its room closed on the media server.
    pub by: Option<Member>,
    /// Who hears of it: its participants.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A guest asked to join and waits for a host.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct GuestWaiting {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The guest.
    pub guest: Guest,
    /// Who hears of it: the meeting's hosts.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A host let a guest in, or turned them away.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct GuestAnswered {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The guest.
    pub guest_id: GuestId,
    /// Whether they were let in.
    pub admitted: bool,
    /// The host who answered.
    pub by: Member,
    /// Who hears of it: the meeting's hosts.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// An attendee gave their consent to a recording or a transcript, declined it, or withdrew it.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct ConsentChanged {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who.
    pub attendee: Attendee,
    /// To what.
    pub kind: ConsentKind,
    /// Whether it is given now.
    pub given: bool,
    /// What they answered, for the application's log. It isn't broadcast, and only they themselves hear that they
    /// declined.
    #[event(skip)]
    pub answer: ConsentAnswer,
    /// Who withdrew it on the attendee's request, for the application's log; nobody when it was the attendee.
    #[event(skip)]
    pub by: Option<Member>,
    /// Who hears of it: the meeting's participants, of a declined consent only who declined.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A host let a scheduled meeting be recorded after it was scheduled, or took that back before anything was recorded.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct RecordingAllowed {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Whether it may be recorded from now on.
    pub allowed: bool,
    /// Who changed it.
    pub by: Member,
    /// Who hears of it: the meeting's participants.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// Someone started recording a meeting: its participants are asked for their consent, and only who gives it is
/// recorded.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct RecordingStarted {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The recording.
    pub recording_id: RecordingId,
    /// What it keeps: the sound, a transcript or both.
    pub records: Records,
    /// Who started it.
    pub by: Member,
    /// Who hears of it: the meeting's participants.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// A meeting is recorded no more.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct RecordingEnded {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The recording.
    pub recording_id: RecordingId,
    /// Who stopped it; nobody when the meeting ended by itself or its room emptied.
    pub by: Option<Member>,
    /// Who hears of it: the meeting's participants.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// The media server didn't start recording someone who consented, however often it was asked, or broke it off.
///
/// It has no room for another recording or can't be reached. The meeting goes on, the room says the recording is
/// interrupted, and the package asks again after one, two, five and then every fifteen minutes.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct RecordingUnavailable {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who hears of it: the meeting's hosts, and who started the recording while they take part.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// The media server records again whoever consented, after it couldn't, for whoever follows the recording and the
/// application's log.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct RecordingResumed {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who hears of it: the meeting's hosts, and who started the recording while they take part.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

/// The sound of an attendee's track is lost, for the application's log.
///
/// Its file never came from the media server, such as when it broke down while it recorded, came without sound that
/// can be read, or its seal broke on the disk. The recording goes on with a new track once the media server is back.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TrackLost {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The recording.
    pub recording_id: RecordingId,
    /// Whose track it was.
    pub attendee: Attendee,
}

/// A recording was listened to or downloaded, for the application's log.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct RecordingAccessed {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The recording.
    pub recording_id: RecordingId,
    /// Who.
    pub by: Member,
    /// Whether they downloaded it, rather than listened to it.
    pub downloaded: bool,
}

/// A recording was deleted with all its files, for the application's log: by a host, or when its time was up.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct RecordingDeleted {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The recording.
    pub recording_id: RecordingId,
    /// Who deleted it; nobody when its time was up.
    pub by: Option<Member>,
}

/// The media server took on recording an attendee's track, for the application's log. It isn't broadcast: the room
/// says who is recorded.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TrackRecordingStarted {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who is recorded.
    pub attendee: Attendee,
}

/// An attendee's track is recorded no more, for the application's log. It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TrackRecordingEnded {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who was recorded.
    pub attendee: Attendee,
    /// Whether the media server failed, so that the track may miss a part or all of it.
    pub failed: bool,
}

/// A meeting's last host is out, and someone else who takes part hosts it now. It isn't broadcast.
///
/// Their account was deleted ([`ForgetMember`](crate::ForgetMember)), or they may not be in meetings any more
/// ([`RecheckRooms`](crate::RecheckRooms)) and host it, too, once they may again.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct HostReplaced {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who hosted it, and is out.
    pub before: Member,
    /// Who hosts it now.
    pub after: Member,
}

/// A meeting was deleted with its guests and its consents. It isn't broadcast.
///
/// Either the account of the last one who took part is gone, and the meeting went at once or, when it was recorded,
/// once the prunes deleted its recordings and transcripts; or its time is up ([`PruneMeetings`](crate::PruneMeetings)).
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct MeetingDeleted {
    /// The meeting that was.
    pub meeting_id: MeetingId,
    /// Whether it went as its time was up, not as nobody was left in it.
    pub expired: bool,
}

/// The time of a meeting is up: its guests went, and when anyone came and left.
///
/// The meeting stays with who took part and their consents while a recording or a transcript of it is kept
/// ([`PruneMeetings`](crate::PruneMeetings)). It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct AttendanceExpired {
    /// The meeting.
    pub meeting_id: MeetingId,
}

/// An attendee came into the meeting's room, as the media server reported, for the application's log, such as of an
/// AI agent that joined. It isn't broadcast: the room shows it.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct AttendeeJoined {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who.
    pub attendee: Attendee,
}

/// An attendee left the meeting's room, as the media server reported, or was taken out of it as they may not be in
/// meetings any more ([`RecheckRooms`](crate::RecheckRooms)). It isn't broadcast.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct AttendeeLeft {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// Who.
    pub attendee: Attendee,
}

/// A member saw which calls they missed, such as in another window: a counter of theirs goes back to nothing.
#[derive(Clone, Copy, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct MissedCallsSeen {
    /// Who saw them, and hears of it.
    pub member: Member,
}

impl Broadcast for MissedCallsSeen {
    fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
        Ok(vec![member_channel(self.member)?])
    }
}

/// Every track of a transcript was written down or given up: it can be read in full.
#[derive(Clone, Debug, Event)]
#[event(broadcast)]
#[non_exhaustive]
pub struct TranscriptReady {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The meeting's title, if it has one.
    pub title: Option<String>,
    /// The transcript.
    pub transcript_id: TranscriptId,
    /// How many tracks couldn't be written down.
    pub missing_parts: i32,
    /// Who hears of it: the meeting's hosts, and who was in the room and still takes part. Who may read it only
    /// because they manage recordings or moderate does not, or they would hear of every transcript.
    #[event(skip)]
    pub recipients: Vec<Member>,
}

macro_rules! heard_by_their_recipients {
    ($($event:ty),*) => {
        $(
            impl Broadcast for $event {
                fn broadcast_on(&self) -> laravel::Result<Vec<Channel>> {
                    self.recipients.iter().map(|member| member_channel(*member)).collect()
                }
            }
        )*
    };
}

heard_by_their_recipients!(
    MeetingCreated,
    Invited,
    ParticipantRemoved,
    CallAnswered,
    ChatOpened,
    MeetingEnded,
    GuestWaiting,
    GuestAnswered,
    ConsentChanged,
    RecordingAllowed,
    RecordingStarted,
    RecordingEnded,
    RecordingUnavailable,
    RecordingResumed,
    TranscriptReady
);

/// The own channel of `member`.
pub(crate) fn member_channel(member: Member) -> laravel::Result<Channel> {
    let (kind, id) = columns_of(member)?;
    let kind = match kind {
        MemberKind::Person => "person",
        MemberKind::Agent => "agent",
    };
    Channel::private(format!("meetings.members.{kind}.{id}"))
}

/// The track of an attendee couldn't be written down, such as because its sound couldn't be read, for the
/// application's log: the transcript misses their part.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TranscriptPartFailed {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The transcript.
    pub transcript_id: TranscriptId,
    /// Whose part it is.
    pub attendee: Attendee,
}

/// A transcript was read, in a search through all of them, too, or downloaded, for the application's log; its words
/// aren't in it, nor what was searched for.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TranscriptAccessed {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The transcript.
    pub transcript_id: TranscriptId,
    /// Who.
    pub by: Member,
    /// Whether they downloaded it as text, rather than read it.
    pub downloaded: bool,
}

/// The lines of an attendee were deleted from a transcript because their consent to it was withdrawn, for the
/// application's log.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TranscriptLinesDeleted {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The transcript.
    pub transcript_id: TranscriptId,
    /// Whose lines they were.
    pub attendee: Attendee,
    /// Who withdrew the consent for them, such as a host on their request; nobody when they did themselves.
    pub by: Option<Member>,
}

/// A transcript was deleted with all its lines, for the application's log: by a host, or when its time was up.
#[derive(Clone, Copy, Debug, Event)]
#[non_exhaustive]
pub struct TranscriptDeleted {
    /// The meeting.
    pub meeting_id: MeetingId,
    /// The transcript.
    pub transcript_id: TranscriptId,
    /// Who deleted it; nobody when its time was up.
    pub by: Option<Member>,
}
