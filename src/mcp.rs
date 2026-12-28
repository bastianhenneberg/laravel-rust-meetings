//! The meetings' tools for MCP clients, on laravel-rust-mcp-access: what the routes do, for the same people and agents.
//!
//! The tools call the functions the routes call. An AI agent of the application uses them with its own token, as
//! itself: it is called, invited and let into rooms as the agent it is.
//!
//! Each tool asks the application whether the token's holder may use meetings and do what the tool does, as every
//! route does, and answers "you may not do that" to anyone who may not, before it reads its arguments. A tool that
//! names a meeting then answers "not found" to anyone who doesn't take part in it, and "you may not do that" to anyone
//! who doesn't host it where the tool is for hosts, and only then reads the rest of its arguments.
//!
//! A tool that changes something runs in the transaction the MCP server opens around it. It locks the meeting it
//! names before it reads anything else, the application's answers included, so that two changes of one meeting wait
//! for each other as they do on the routes.

use std::marker::PhantomData;
use std::sync::Arc;

use laravel::db::{self, col};
use laravel::lang;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{ConversationId, Member};
use laravel_rust_mcp_access::{Called, CalledBy, Effect, McpHolder, McpRequest, Tool, arguments};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::consents::may_withdraw;
use crate::http::guests::guest_link;
use crate::http::meetings::{self as routes, GuestLinkInput, ListQuery, hosts, name_search, taking_part};
use crate::http::{consent_kind_argument, parsed};
use crate::kept::{manages_recordings, reach, titles_of};
use crate::locking::lock_on_sqlite;
use crate::messages::{
    ATTENDEE_INVALID, ONLY_THE_PERSON, TOOL_MEETING_ANSWER, TOOL_MEETING_CALL, TOOL_MEETING_CALLS_LIST,
    TOOL_MEETING_CALLS_SEEN, TOOL_MEETING_CONSENT_GIVE, TOOL_MEETING_CONSENT_WITHDRAW, TOOL_MEETING_CREATE,
    TOOL_MEETING_END, TOOL_MEETING_GET, TOOL_MEETING_GUEST_ADMIT, TOOL_MEETING_GUEST_LINK,
    TOOL_MEETING_GUEST_TURN_AWAY, TOOL_MEETING_GUESTS_LIST, TOOL_MEETING_HANG_UP, TOOL_MEETING_INVITE,
    TOOL_MEETING_JOIN_TOKEN, TOOL_MEETING_MESSAGE, TOOL_MEETING_PEOPLE, TOOL_MEETING_RECORDING_ALLOW,
    TOOL_MEETING_RECORDING_DELETE, TOOL_MEETING_RECORDING_START, TOOL_MEETING_RECORDING_STOP,
    TOOL_MEETING_RECORDINGS_LIST, TOOL_MEETING_REMOVE, TOOL_MEETING_SETTINGS_GET, TOOL_MEETING_SETTINGS_UPDATE,
    TOOL_MEETING_TRANSCRIPT_DELETE, TOOL_MEETING_TRANSCRIPT_READ, TOOL_MEETING_TRANSCRIPTS_LIST,
    TOOL_MEETING_TRANSCRIPTS_SEARCH, TOOL_MEETINGS_LIST,
};
use crate::recordings::may_record_in;
use crate::refused::{invalid, refused};
use crate::{Attendee, GuestId, MeetingAbility, MeetingAccount, MeetingId, MeetingKind, RecordingId, TranscriptId};

/// A holder of MCP tokens who may be someone meetings ask: the application's account behind a token, a person or an
/// AI agent.
///
/// ```ignore
/// use laravel_rust_meetings::mcp::MeetingHolder;
///
/// impl MeetingHolder for User {
///     fn meeting_account(&self) -> Option<impl MeetingAccount + '_> {
///         Some(self)
///     }
/// }
/// ```
///
/// The tools ask [`MeetingAccount::may`] of this account, not of the token, as the chat's tools do.
///
/// An agent at one of the application's MCP entrances (`McpEntrance`) calls without a token: a `may` that asks
/// `laravel_rust_api_tokens::current_token()` gets `None` for it, as in the browser. Where its entrance's `caller`
/// builds the holder, leave out whatever the person holds only in the browser, such as a super admin's powers.
pub trait MeetingHolder: McpHolder {
    /// The account behind the token, a person or an agent; none for a holder meetings don't know, whom the tools
    /// answer "you may not do that".
    fn meeting_account(&self) -> Option<impl MeetingAccount + '_>;
}

/// The meetings' tools in `area` of the application, one for each route of signed-in accounts:
///
/// | Tool | Ability besides `Use` | Does |
/// |---|---|---|
/// | `meetings_list` | | lists the holder's open, past or running meetings |
/// | `meeting_get` | | shows a meeting with its participants, and its guests to a host |
/// | `meeting_create` | `Schedule`, but not for a huddle | schedules a meeting, or starts a huddle in a conversation |
/// | `meeting_call` | | calls a person or an agent |
/// | `meeting_calls_list` | | lists the holder's calls, those they missed among them |
/// | `meeting_calls_seen` | | notes that the holder saw which calls they missed |
/// | `meeting_settings_get` | | shows what the holder set for themselves, such as their ringtone |
/// | `meeting_settings_update` | | changes it |
/// | `meeting_people` | | finds people and agents by name whom the holder may invite or call, with their keys |
/// | `meeting_answer` | | accepts or declines a call |
/// | `meeting_invite` | | invites people and agents, as a host |
/// | `meeting_message` | `Chat` | writes in the meeting's chat; a call's first message opens it |
/// | `meeting_remove` | | takes a participant out, as a host, or leaves |
/// | `meeting_join_token` | | gives the media server's address and a token to join |
/// | `meeting_hang_up` | | hangs up a call, which ends one between two for both |
/// | `meeting_end` | | ends a meeting for everyone, as a host |
/// | `meeting_guest_link` | `InviteGuests` | gives a signed link for guests, as a host |
/// | `meeting_guests_list` | | lists the guests, as a host |
/// | `meeting_guest_admit` | | lets a waiting guest in, as a host |
/// | `meeting_guest_turn_away` | | turns a guest away, as a host |
/// | `meeting_recording_allow` | `Record` | lets a scheduled meeting be recorded after all, as a host, or no more |
/// | `meeting_recording_start` | `Record` | starts recording, as a host, in a call or a huddle from its room, for the sound, a transcript or both |
/// | `meeting_recording_stop` | `Use` | stops recording, as a host, in a call or a huddle also with `Record` |
/// | `meeting_consent_give` | | gives the holder's consent to a recording or a transcript |
/// | `meeting_consent_withdraw` | | declines it, or withdraws it; as a host or whoever recorded the call or the huddle, an attendee's on their request |
/// | `meeting_recordings_list` | | lists the kept recordings of a meeting the holder may listen to; without a meeting, of every meeting, with `ManageRecordings` |
/// | `meeting_recording_delete` | | deletes a recording with all its files, as a host, or as whoever started it in a call or a huddle |
/// | `meeting_transcripts_list` | | lists every transcript the holder may read, a call's and a huddle's among them |
/// | `meeting_transcripts_search` | | searches every transcript the holder may read for words |
/// | `meeting_transcript_read` | | reads the transcripts of a meeting the holder may read |
/// | `meeting_transcript_delete` | | deletes a transcript with all its lines, as a host, or as whoever started it in a call or a huddle |
///
/// An agent at one of the application's MCP entrances (`McpEntrance`) acts for its person, but three tools stay closed
/// to it and answer [`ONLY_THE_PERSON`]: `meeting_consent_give`, `meeting_join_token` and `meeting_guest_admit`. Only
/// the person gives their consent, joins under their name, or lets a guest in.
///
/// ```ignore
/// let tools = laravel_rust_meetings::mcp::tools::<User>(Area::Meetings);
/// ```
#[must_use]
pub fn tools<H: MeetingHolder>(area: H::Area) -> Vec<Arc<dyn Tool<H>>> {
    Action::ALL
        .into_iter()
        .map(|action| {
            Arc::new(MeetingTool::<H> {
                action,
                area,
                holder: PhantomData,
            }) as Arc<dyn Tool<H>>
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    MeetingsList,
    MeetingGet,
    MeetingCreate,
    MeetingCall,
    MeetingCallsList,
    MeetingCallsSeen,
    MeetingSettingsGet,
    MeetingSettingsUpdate,
    MeetingPeople,
    MeetingAnswer,
    MeetingInvite,
    MeetingMessage,
    MeetingRemove,
    MeetingJoinToken,
    MeetingHangUp,
    MeetingEnd,
    MeetingGuestLink,
    MeetingGuestsList,
    MeetingGuestAdmit,
    MeetingGuestTurnAway,
    MeetingRecordingAllow,
    MeetingRecordingStart,
    MeetingRecordingStop,
    MeetingConsentGive,
    MeetingConsentWithdraw,
    MeetingRecordingsList,
    MeetingRecordingDelete,
    MeetingTranscriptsList,
    MeetingTranscriptsSearch,
    MeetingTranscriptRead,
    MeetingTranscriptDelete,
}

impl Action {
    const ALL: [Self; 31] = [
        Self::MeetingsList,
        Self::MeetingGet,
        Self::MeetingCreate,
        Self::MeetingCall,
        Self::MeetingCallsList,
        Self::MeetingCallsSeen,
        Self::MeetingSettingsGet,
        Self::MeetingSettingsUpdate,
        Self::MeetingPeople,
        Self::MeetingAnswer,
        Self::MeetingInvite,
        Self::MeetingMessage,
        Self::MeetingRemove,
        Self::MeetingJoinToken,
        Self::MeetingHangUp,
        Self::MeetingEnd,
        Self::MeetingGuestLink,
        Self::MeetingGuestsList,
        Self::MeetingGuestAdmit,
        Self::MeetingGuestTurnAway,
        Self::MeetingRecordingAllow,
        Self::MeetingRecordingStart,
        Self::MeetingRecordingStop,
        Self::MeetingConsentGive,
        Self::MeetingConsentWithdraw,
        Self::MeetingRecordingsList,
        Self::MeetingRecordingDelete,
        Self::MeetingTranscriptsList,
        Self::MeetingTranscriptsSearch,
        Self::MeetingTranscriptRead,
        Self::MeetingTranscriptDelete,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::MeetingsList => "meetings_list",
            Self::MeetingGet => "meeting_get",
            Self::MeetingCreate => "meeting_create",
            Self::MeetingCall => "meeting_call",
            Self::MeetingCallsList => "meeting_calls_list",
            Self::MeetingCallsSeen => "meeting_calls_seen",
            Self::MeetingSettingsGet => "meeting_settings_get",
            Self::MeetingSettingsUpdate => "meeting_settings_update",
            Self::MeetingPeople => "meeting_people",
            Self::MeetingAnswer => "meeting_answer",
            Self::MeetingInvite => "meeting_invite",
            Self::MeetingMessage => "meeting_message",
            Self::MeetingRemove => "meeting_remove",
            Self::MeetingJoinToken => "meeting_join_token",
            Self::MeetingHangUp => "meeting_hang_up",
            Self::MeetingEnd => "meeting_end",
            Self::MeetingGuestLink => "meeting_guest_link",
            Self::MeetingGuestsList => "meeting_guests_list",
            Self::MeetingGuestAdmit => "meeting_guest_admit",
            Self::MeetingGuestTurnAway => "meeting_guest_turn_away",
            Self::MeetingRecordingAllow => "meeting_recording_allow",
            Self::MeetingRecordingStart => "meeting_recording_start",
            Self::MeetingRecordingStop => "meeting_recording_stop",
            Self::MeetingConsentGive => "meeting_consent_give",
            Self::MeetingConsentWithdraw => "meeting_consent_withdraw",
            Self::MeetingRecordingsList => "meeting_recordings_list",
            Self::MeetingRecordingDelete => "meeting_recording_delete",
            Self::MeetingTranscriptsList => "meeting_transcripts_list",
            Self::MeetingTranscriptsSearch => "meeting_transcripts_search",
            Self::MeetingTranscriptRead => "meeting_transcript_read",
            Self::MeetingTranscriptDelete => "meeting_transcript_delete",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::MeetingsList => TOOL_MEETINGS_LIST,
            Self::MeetingGet => TOOL_MEETING_GET,
            Self::MeetingCreate => TOOL_MEETING_CREATE,
            Self::MeetingCall => TOOL_MEETING_CALL,
            Self::MeetingCallsList => TOOL_MEETING_CALLS_LIST,
            Self::MeetingCallsSeen => TOOL_MEETING_CALLS_SEEN,
            Self::MeetingSettingsGet => TOOL_MEETING_SETTINGS_GET,
            Self::MeetingSettingsUpdate => TOOL_MEETING_SETTINGS_UPDATE,
            Self::MeetingPeople => TOOL_MEETING_PEOPLE,
            Self::MeetingAnswer => TOOL_MEETING_ANSWER,
            Self::MeetingInvite => TOOL_MEETING_INVITE,
            Self::MeetingMessage => TOOL_MEETING_MESSAGE,
            Self::MeetingRemove => TOOL_MEETING_REMOVE,
            Self::MeetingJoinToken => TOOL_MEETING_JOIN_TOKEN,
            Self::MeetingHangUp => TOOL_MEETING_HANG_UP,
            Self::MeetingEnd => TOOL_MEETING_END,
            Self::MeetingGuestLink => TOOL_MEETING_GUEST_LINK,
            Self::MeetingGuestsList => TOOL_MEETING_GUESTS_LIST,
            Self::MeetingGuestAdmit => TOOL_MEETING_GUEST_ADMIT,
            Self::MeetingGuestTurnAway => TOOL_MEETING_GUEST_TURN_AWAY,
            Self::MeetingRecordingAllow => TOOL_MEETING_RECORDING_ALLOW,
            Self::MeetingRecordingStart => TOOL_MEETING_RECORDING_START,
            Self::MeetingRecordingStop => TOOL_MEETING_RECORDING_STOP,
            Self::MeetingConsentGive => TOOL_MEETING_CONSENT_GIVE,
            Self::MeetingConsentWithdraw => TOOL_MEETING_CONSENT_WITHDRAW,
            Self::MeetingRecordingsList => TOOL_MEETING_RECORDINGS_LIST,
            Self::MeetingRecordingDelete => TOOL_MEETING_RECORDING_DELETE,
            Self::MeetingTranscriptsList => TOOL_MEETING_TRANSCRIPTS_LIST,
            Self::MeetingTranscriptsSearch => TOOL_MEETING_TRANSCRIPTS_SEARCH,
            Self::MeetingTranscriptRead => TOOL_MEETING_TRANSCRIPT_READ,
            Self::MeetingTranscriptDelete => TOOL_MEETING_TRANSCRIPT_DELETE,
        }
    }

    /// What the holder may do besides using meetings, as the matching route asks.
    const fn ability(self) -> MeetingAbility {
        match self {
            Self::MeetingGuestLink => MeetingAbility::InviteGuests,
            Self::MeetingMessage => MeetingAbility::Chat,
            Self::MeetingRecordingAllow | Self::MeetingRecordingStart => MeetingAbility::Record,
            _ => MeetingAbility::Use,
        }
    }

    /// A join token and a guest link write little themselves, but let their holder in: a token that only reads gets
    /// neither.
    const fn effect(self) -> Effect {
        match self {
            Self::MeetingsList
            | Self::MeetingGet
            | Self::MeetingCallsList
            | Self::MeetingSettingsGet
            | Self::MeetingPeople
            | Self::MeetingGuestsList
            | Self::MeetingRecordingsList
            | Self::MeetingTranscriptsList
            | Self::MeetingTranscriptsSearch
            | Self::MeetingTranscriptRead => Effect::Reads,
            Self::MeetingCreate | Self::MeetingCall | Self::MeetingMessage | Self::MeetingGuestLink => Effect::Creates,
            Self::MeetingCallsSeen
            | Self::MeetingSettingsUpdate
            | Self::MeetingAnswer
            | Self::MeetingInvite
            | Self::MeetingJoinToken
            | Self::MeetingGuestAdmit
            | Self::MeetingGuestTurnAway
            | Self::MeetingRecordingAllow
            | Self::MeetingRecordingStart
            | Self::MeetingRecordingStop
            | Self::MeetingConsentGive => Effect::Updates,
            Self::MeetingRemove
            | Self::MeetingHangUp
            | Self::MeetingEnd
            | Self::MeetingConsentWithdraw
            | Self::MeetingRecordingDelete
            | Self::MeetingTranscriptDelete => Effect::Deletes,
        }
    }

    /// Whether `called_by` may use the tool. Consent to a recording is the person's own declaration (GDPR Art. 7), and
    /// a join token lets its holder into the room under the person's name: an agent at an entrance does neither. Nor
    /// does it let guests in: it could come as one through the link it handed out itself.
    const fn admits(self, called_by: CalledBy<'_>) -> bool {
        match called_by {
            CalledBy::Token(_) => true,
            CalledBy::Agent(_) => !matches!(
                self,
                Self::MeetingConsentGive | Self::MeetingJoinToken | Self::MeetingGuestAdmit
            ),
        }
    }

    const fn names_a_meeting(self) -> bool {
        !matches!(
            self,
            Self::MeetingsList
                | Self::MeetingCreate
                | Self::MeetingCall
                | Self::MeetingCallsList
                | Self::MeetingCallsSeen
                | Self::MeetingSettingsGet
                | Self::MeetingSettingsUpdate
                | Self::MeetingPeople
                | Self::MeetingRecordingsList
                | Self::MeetingTranscriptsList
                | Self::MeetingTranscriptsSearch
        )
    }

    /// The arguments it takes, and which of them it needs.
    const fn fields(self) -> (&'static [&'static str], &'static [&'static str]) {
        const MEETING: &[&str] = &["meeting"];
        match self {
            Self::MeetingsList => (&["shelf", "before"], &[]),
            Self::MeetingGet
            | Self::MeetingJoinToken
            | Self::MeetingHangUp
            | Self::MeetingEnd
            | Self::MeetingGuestsList
            | Self::MeetingRecordingStop => (MEETING, MEETING),
            Self::MeetingRecordingAllow => (&["meeting", "allowed"], MEETING),
            Self::MeetingRecordingStart => (&["meeting", "records"], MEETING),
            Self::MeetingCreate => (
                &[
                    "title",
                    "starts_at",
                    "ends_at",
                    "members",
                    "context_kind",
                    "context_id",
                    "allows_guests",
                    "allows_recording",
                    "conversation",
                ],
                &[],
            ),
            Self::MeetingCall => (&["member"], &["member"]),
            Self::MeetingCallsList => (&["before"], &[]),
            Self::MeetingCallsSeen | Self::MeetingSettingsGet => (&[], &[]),
            Self::MeetingSettingsUpdate => (&["ring_sound"], &["ring_sound"]),
            Self::MeetingPeople => (&["name"], &["name"]),
            Self::MeetingAnswer => (&["meeting", "answer"], &["meeting", "answer"]),
            Self::MeetingInvite => (&["meeting", "members"], &["meeting", "members"]),
            Self::MeetingMessage => (&["meeting", "body"], &["meeting", "body"]),
            Self::MeetingRemove => (&["meeting", "member"], &["meeting", "member"]),
            Self::MeetingGuestLink => (&["meeting", "valid_for_hours"], MEETING),
            Self::MeetingGuestAdmit | Self::MeetingGuestTurnAway => (&["meeting", "guest"], &["meeting", "guest"]),
            Self::MeetingConsentGive => (&["meeting", "kind"], &["meeting", "kind"]),
            Self::MeetingConsentWithdraw => (&["meeting", "kind", "attendee"], &["meeting", "kind"]),
            Self::MeetingRecordingsList => (&["meeting", "before"], &[]),
            Self::MeetingRecordingDelete => (&["meeting", "recording"], &["meeting", "recording"]),
            Self::MeetingTranscriptsList => (&["before_transcript"], &[]),
            Self::MeetingTranscriptsSearch => (&["query", "before_line"], &["query"]),
            Self::MeetingTranscriptRead => (&["meeting", "transcript", "query", "from_line", "limit"], MEETING),
            Self::MeetingTranscriptDelete => (&["meeting", "transcript"], &["meeting", "transcript"]),
        }
    }

    /// The JSON Schema of its arguments, which takes no others.
    fn schema(self) -> Map<String, Value> {
        let (fields, required) = self.fields();
        let properties: Map<String, Value> = fields
            .iter()
            .map(|field| ((*field).to_owned(), property(field)))
            .collect();
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(properties));
        schema.insert("required".to_owned(), json!(required));
        schema.insert("additionalProperties".to_owned(), json!(false));
        schema
    }

    /// Locks what it changes first, then asks for the rights, then whether the holder takes part, then reads the
    /// arguments, then does what the route does.
    async fn run<H: MeetingHolder>(self, holder: &H, input: Value) -> laravel::Result<Value> {
        let account = holder.meeting_account().or_abort(403)?;
        let user = &account;
        if self.effect() != Effect::Reads {
            lock_ahead(&input).await?;
        }
        let may = user.may(MeetingAbility::Use).await?
            && (self.ability() == MeetingAbility::Use || user.may(self.ability()).await?);
        laravel::abort_unless(may, 403)?;
        if !self.names_a_meeting() {
            return self.alone(user, input).await;
        }
        let MeetingKey { meeting } = key(&input).await?;
        self.on_meeting(user, meeting, input).await
    }

    /// What a tool that names no meeting does.
    async fn alone(self, user: &impl MeetingAccount, input: Value) -> laravel::Result<Value> {
        match self {
            Self::MeetingsList => {
                let asked: ListQuery = arguments(input).await?;
                answer(&Listing {
                    meetings: routes::listed(user.member(), &asked).await?,
                })
            }
            Self::MeetingCreate if input.get("conversation").is_some() => {
                answer(&routes::huddle(user, arguments(input).await?).await?)
            }
            Self::MeetingCreate => {
                laravel::abort_unless(user.may(MeetingAbility::Schedule).await?, 403)?;
                answer(&routes::scheduled(user, arguments(input).await?).await?)
            }
            Self::MeetingCall => answer(&routes::called(user, arguments(input).await?).await?),
            Self::MeetingCallsList => {
                let CallsPage { before } = arguments(input).await?;
                answer(&Calls {
                    calls: crate::calls_of(user.member(), before).await?,
                })
            }
            Self::MeetingCallsSeen => crate::see_missed_calls(user.member()).await.map(nothing),
            Self::MeetingSettingsGet => answer(&crate::settings_of(user.member()).await?),
            Self::MeetingSettingsUpdate => routes::settings_changed(user.member(), arguments(input).await?)
                .await
                .map(nothing),
            Self::MeetingPeople => {
                let PeopleSearch { name } = arguments(input).await?;
                let found = crate::find_people(user, &name_search("name", &name)?).await?;
                answer(&People {
                    people: found
                        .into_iter()
                        .map(|person| Person {
                            key: person.member().to_string(),
                            name: person.profile().name.clone(),
                        })
                        .collect(),
                })
            }
            Self::MeetingRecordingsList if input.get("meeting").is_some() => {
                let MeetingKey { meeting } = key(&input).await?;
                answer(&Recordings {
                    recordings: crate::recordings_of(meeting, user).await?,
                })
            }
            Self::MeetingRecordingsList => {
                laravel::abort_unless(user.may(MeetingAbility::ManageRecordings).await?, 403)?;
                let RecordingsPage { before } = arguments(input).await?;
                answer(&Recordings {
                    recordings: crate::all_recordings(user, before).await?,
                })
            }
            Self::MeetingTranscriptsList => {
                let TranscriptsPage { before_transcript } = arguments(input).await?;
                listed(crate::all_transcripts(user, before_transcript).await?).await
            }
            Self::MeetingTranscriptsSearch => {
                let Search { query, before_line } = arguments(input).await?;
                let hits = crate::search_transcripts(user, &query, before_line).await?;
                answer(&Hits {
                    hits: hits
                        .into_iter()
                        .map(|hit| Hit {
                            meeting: hit.meeting_id,
                            kind: hit.kind,
                            title: hit.title,
                            recorded_at: hit.started_at,
                            transcript: hit.transcript_id,
                            line: hit.line.id,
                            at: crate::clock(hit.line.start_ms),
                            speaker: hit.speaker,
                            text: hit.line.text,
                        })
                        .collect(),
                })
            }
            _ => unreachable!("{} names a meeting", self.name()),
        }
    }

    /// What a tool does with the meeting `id` it names: who doesn't take part hears `404` before it reads the rest.
    async fn on_meeting(self, user: &impl MeetingAccount, id: MeetingId, input: Value) -> laravel::Result<Value> {
        let member = user.member();
        match self {
            Self::MeetingGet => answer(&crate::meeting(id, user).await?),
            Self::MeetingJoinToken => answer(&crate::join(id, user).await?),
            Self::MeetingHangUp => answer(&routes::hung_up(id, member).await?),
            Self::MeetingEnd => crate::end(id, user).await.map(nothing),
            Self::MeetingGuestsList => answer(&Guests {
                guests: crate::guests_of(id, user).await?,
            }),
            Self::MeetingRecordingAllow => {
                hosts(id, user).await?;
                let PermissionInput { allowed } = arguments(input).await?;
                if allowed.unwrap_or(true) {
                    crate::allow_recording(id, user).await.map(nothing)
                } else {
                    crate::disallow_recording(id, user).await.map(nothing)
                }
            }
            Self::MeetingRecordingStart => {
                may_record_in(id, user).await?;
                let RecordsInput { records } = arguments(input).await?;
                let records = routes::records_of(records.as_deref())?;
                answer(&crate::start_recording(id, user, records).await?)
            }
            Self::MeetingRecordingStop => crate::stop_recording(id, user).await.map(nothing),
            Self::MeetingAnswer => {
                taking_part(id, member).await?;
                routes::answered(id, member, arguments(input).await?).await.map(nothing)
            }
            Self::MeetingInvite => {
                hosts(id, user).await?;
                answer(&routes::invited(id, user, arguments(input).await?).await?)
            }
            Self::MeetingMessage => {
                taking_part(id, member).await?;
                answer(&routes::written(id, member, arguments(input).await?).await?)
            }
            Self::MeetingRemove => {
                taking_part(id, member).await?;
                let MemberKey { member: removed } = arguments(input).await?;
                let removed = parsed("member", removed.parse::<Member>())?;
                crate::remove(id, user, removed).await.map(nothing)
            }
            Self::MeetingGuestLink => {
                crate::guests::hand_out_guest_link(id, user).await?;
                let GuestLinkInput { valid_for_hours } = arguments(input).await?;
                answer(&guest_link(id, valid_for_hours)?)
            }
            Self::MeetingGuestAdmit | Self::MeetingGuestTurnAway => {
                hosts(id, user).await?;
                let GuestKey { guest } = arguments(input).await?;
                if self == Self::MeetingGuestAdmit {
                    crate::admit(id, user, guest).await.map(nothing)
                } else {
                    crate::turn_away(id, user, guest).await.map(nothing)
                }
            }
            Self::MeetingRecordingDelete => {
                manages_recordings(id, user).await?;
                let RecordingKey { recording } = arguments(input).await?;
                crate::delete_recording(id, recording, user).await.map(nothing)
            }
            Self::MeetingTranscriptRead => {
                reach(id, user).await?;
                let Reading {
                    transcript,
                    query,
                    from_line,
                    limit,
                } = arguments(input).await?;
                read(id, user, transcript, query.as_deref(), from_line, limit).await
            }
            Self::MeetingTranscriptDelete => {
                manages_recordings(id, user).await?;
                let TranscriptKey { transcript } = arguments(input).await?;
                crate::delete_transcript(id, transcript, user).await.map(nothing)
            }
            Self::MeetingConsentGive | Self::MeetingConsentWithdraw => self.on_consent(user, id, input).await,
            _ => unreachable!("{} names no meeting", self.name()),
        }
    }

    /// Gives the holder's consent to be recorded in the meeting `id`, or withdraws it, or with `attendee` someone else's
    /// on their request.
    async fn on_consent(self, user: &impl MeetingAccount, id: MeetingId, input: Value) -> laravel::Result<Value> {
        if self == Self::MeetingConsentWithdraw && input.get("attendee").is_some() {
            manages_recordings(id, user).await?;
            let OnRequest { kind, attendee } = arguments(input).await?;
            let attendee = attendee
                .parse::<Attendee>()
                .map_err(|_unparsed| invalid("attendee", ATTENDEE_INVALID))?;
            let kind = consent_kind_argument(&kind)?;
            return crate::withdraw_consent_for(id, attendee, kind, user).await.map(nothing);
        }
        let attendee = Attendee::Member(user.member());
        if self == Self::MeetingConsentGive {
            taking_part(id, user.member()).await?;
        } else {
            may_withdraw(id, attendee).await?;
        }
        let KindKey { kind } = arguments(input).await?;
        let kind = consent_kind_argument(&kind)?;
        if self == Self::MeetingConsentGive {
            crate::give_consent(id, attendee, kind).await.map(nothing)
        } else {
            crate::withdraw_consent(id, attendee, kind).await.map(nothing)
        }
    }
}

/// How many lines `meeting_transcript_read` answers at most.
const MAX_LINES_READ: u64 = 500;

/// `transcripts`, each with the kind and the title of its meeting.
async fn listed(transcripts: Vec<crate::Transcript>) -> laravel::Result<Value> {
    let meetings = titles_of(transcripts.iter().map(|transcript| transcript.meeting_id).collect()).await?;
    answer(&Transcripts {
        transcripts: transcripts
            .into_iter()
            .map(|transcript| {
                let meeting = meetings.iter().find(|meeting| meeting.id == transcript.meeting_id);
                ListedTranscript {
                    transcript: transcript.id,
                    meeting: transcript.meeting_id,
                    kind: meeting.map_or(MeetingKind::Scheduled, |meeting| meeting.kind),
                    title: meeting.and_then(|meeting| meeting.title.clone()),
                    recorded_at: transcript.started_at,
                    ended_at: transcript.ended_at,
                    state: transcript.state,
                    speakers: transcript.speakers.into_iter().map(|speaker| speaker.name).collect(),
                }
            })
            .collect(),
    })
}

/// The lines of the transcript `transcript` of the meeting `id`, or of its newest, from the line `from_line` on, at
/// most `limit` of them.
async fn read(
    id: MeetingId,
    user: &impl MeetingAccount,
    transcript: Option<TranscriptId>,
    query: Option<&str>,
    from_line: Option<u64>,
    limit: Option<u64>,
) -> laravel::Result<Value> {
    let transcripts = crate::transcripts_of(id, user).await?;
    let chosen = match transcript {
        Some(transcript) => transcripts.iter().find(|kept| kept.id == transcript).or_abort(404)?,
        None => transcripts.first().or_abort(404)?,
    };
    let lines = crate::read_transcript(id, chosen.id, user, query).await?;
    let total = lines.len();
    let skip = usize::try_from(from_line.unwrap_or(0)).unwrap_or(usize::MAX);
    let take = usize::try_from(limit.unwrap_or(MAX_LINES_READ).clamp(1, MAX_LINES_READ)).unwrap_or(usize::MAX);
    answer(&Read {
        transcripts: transcripts.iter().map(|kept| kept.id).collect(),
        transcript: chosen,
        total,
        lines: lines
            .into_iter()
            .skip(skip)
            .take(take)
            .map(|line| Said {
                at: crate::clock(line.start_ms),
                speaker: chosen
                    .speakers
                    .iter()
                    .find(|speaker| speaker.id == line.speaker_id)
                    .map_or_else(String::new, |speaker| speaker.name.clone()),
                text: line.text,
            })
            .collect(),
    })
}

/// The JSON Schema of the argument `field`.
fn property(field: &str) -> Value {
    let key = |of: &str| json!({ "type": "integer", "minimum": 1, "description": format!("the {of}'s key") });
    let member = json!({
        "type": "string",
        "pattern": "^[pa]:[0-9]+$",
        "description": "p:12 for a person, a:3 for an agent",
    });
    let moment = json!({ "type": "string", "format": "date-time" });
    match field {
        "meeting" => key("meeting"),
        "guest" => key("guest"),
        "recording" => key("recording"),
        "attendee" => json!({
            "type": "string",
            "pattern": "^[pag]:[0-9]+$",
            "description": "withdraws this attendee's consent on their request, as a host or whoever recorded the call or the huddle: p:12 for a person, a:3 for an agent, g:7 for a guest",
        }),
        "conversation" => json!({
            "type": "integer",
            "minimum": 1,
            "description": "starts a huddle in this conversation of the chat instead of scheduling a meeting",
        }),
        "shelf" => json!({
            "type": "string",
            "enum": ["open", "past", "running"],
            "default": "open",
            "description": "open: running or to come; past: ended or missed; running: running now, with the huddles of the holder's conversations",
        }),
        "before" => json!({ "type": "integer", "description": "the page before this meeting" }),
        "title" => json!({ "type": "string", "maxLength": 120 }),
        "starts_at" => with_description(moment, format!("at most {} months from now", crate::MAX_MONTHS_AHEAD)),
        "ends_at" => with_description(
            moment,
            format!("after starts_at, at most {} hours after it", crate::MAX_MEETING_HOURS),
        ),
        "name" => json!({
            "type": "string",
            "maxLength": crate::MAX_NAME_SEARCH_CHARS,
            "description": "a part of the name",
        }),
        "member" => member,
        "members" => json!({ "type": "array", "items": member, "maxItems": crate::MAX_INVITED_AT_ONCE }),
        "context_kind" => json!({ "type": "string", "description": "such as project" }),
        "context_id" => json!({ "type": "integer" }),
        "allows_guests" => json!({ "type": "boolean", "default": false }),
        "allowed" => json!({ "type": "boolean", "default": true }),
        "allows_recording" => json!({
            "type": "boolean",
            "default": false,
            "description": "lets its hosts record it, which needs the right to record",
        }),
        "ring_sound" => json!({ "type": "boolean", "description": "whether a call that rings plays a sound" }),
        "answer" => json!({ "type": "string", "enum": ["accept", "decline"] }),
        "body" => json!({
            "type": "string",
            "maxLength": laravel_rust_chat::MAX_BODY_CHARS,
            "description": "Markdown, <@p:12> mentions someone in the chat",
        }),
        "valid_for_hours" => json!({
            "type": "integer",
            "minimum": 1,
            "maximum": crate::MAX_GUEST_LINK_HOURS,
            "default": 24,
        }),
        "kind" => json!({ "type": "string", "enum": ["recording", "transcript"] }),
        "records" => json!({
            "type": "string",
            "enum": ["sound", "transcript", "sound_and_transcript"],
            "default": "sound",
            "description": "what everyone is asked to consent to: their sound, a transcript of what they say, or both",
        }),
        "transcript" => json!({
            "type": "integer",
            "minimum": 1,
            "description": "the transcript's key; the newest of the meeting without",
        }),
        "query" => json!({
            "type": "string",
            "maxLength": crate::MAX_QUERY_CHARS,
            "description": "words a line has",
        }),
        "before_transcript" => json!({ "type": "integer", "description": "the page before this transcript" }),
        "before_line" => json!({ "type": "integer", "description": "the page before this line" }),
        "from_line" => json!({
            "type": "integer",
            "minimum": 0,
            "default": 0,
            "description": "how many lines to skip",
        }),
        "limit" => json!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_LINES_READ,
            "default": MAX_LINES_READ,
        }),
        _ => json!({}),
    }
}

/// `schema` with `description`.
fn with_description(mut schema: Value, description: String) -> Value {
    schema["description"] = Value::String(description);
    schema
}

/// Locks what a change will change before anything else is read: the meeting it names, or the conversation a huddle
/// starts in. A key that names nothing locks nothing and is refused later.
async fn lock_ahead(input: &Value) -> laravel::Result<()> {
    let meeting = input
        .get("meeting")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .map_or(MeetingId::new(0), MeetingId::new);
    lock_on_sqlite(meeting).await?;
    if meeting.get() > 0 {
        db::table("meetings")
            .filter(col("id").eq(meeting))
            .lock_for_update()
            .value::<MeetingId>("id")
            .await?;
    }
    if let Some(conversation) = conversation_named(input) {
        db::table("chat_conversations")
            .filter(col("id").eq(conversation))
            .lock_for_update()
            .value::<i64>("id")
            .await?;
    }
    Ok(())
}

/// The conversation the arguments name, when they name one by a key.
fn conversation_named(input: &Value) -> Option<ConversationId> {
    input
        .get("conversation")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .map(ConversationId::new)
}

/// The key the arguments hold, read alone: a validation error for one that is missing or no key.
async fn key<K: for<'de> Deserialize<'de> + laravel::validation::Validate + Sync>(input: &Value) -> laravel::Result<K> {
    arguments(input.clone()).await
}

/// The answer of a tool that changes something and has nothing more to say.
fn nothing((): ()) -> Value {
    json!({})
}

/// The JSON of `value`, which a client gets as text and as structured content.
fn answer(value: &impl Serialize) -> laravel::Result<Value> {
    Ok(serde_json::to_value(value)?)
}

struct MeetingTool<H: McpHolder> {
    action: Action,
    area: H::Area,
    holder: PhantomData<fn() -> H>,
}

impl<H: MeetingHolder> Tool<H> for MeetingTool<H> {
    fn name(&self) -> &'static str {
        self.action.name()
    }

    fn area(&self) -> H::Area {
        self.area
    }

    fn effect(&self) -> Effect {
        self.action.effect()
    }

    fn description(&self, _: &H) -> String {
        lang::get!(self.action.description())
    }

    fn input_schema(&self) -> Map<String, Value> {
        self.action.schema()
    }

    fn call<'a>(&'a self, user: &'a H, arguments: Value, request: &'a McpRequest) -> Called<'a> {
        if !self.action.admits(request.called_by()) {
            return Box::pin(async { Err(refused(ONLY_THE_PERSON)) });
        }
        Box::pin(self.action.run(user, arguments))
    }
}

/// The meeting a tool names.
#[laravel::input]
struct MeetingKey {
    #[validate(required)]
    meeting: MeetingId,
}

/// The participant to take out, such as `p:12`.
#[laravel::input]
struct MemberKey {
    #[validate(required)]
    member: String,
}

/// The guest a host lets in or turns away.
#[laravel::input]
struct GuestKey {
    #[validate(required)]
    guest: GuestId,
}

/// The kind of a consent.
#[laravel::input]
struct KindKey {
    #[validate(required)]
    kind: String,
}

/// The recording to delete.
#[laravel::input]
struct RecordingKey {
    #[validate(required)]
    recording: RecordingId,
}

/// Whether a meeting may be recorded; it may, unless said otherwise.
#[laravel::input]
struct PermissionInput {
    allowed: Option<bool>,
}

/// What a recording asks everyone for.
#[laravel::input]
struct RecordsInput {
    records: Option<String>,
}

/// A part of the names to find.
#[laravel::input]
struct PeopleSearch {
    #[validate(required)]
    name: String,
}

/// Words to search every transcript for, and the page.
#[laravel::input]
struct Search {
    #[validate(required)]
    query: String,
    before_line: Option<i64>,
}

/// Which transcript of a meeting to read, and which of its lines.
#[laravel::input]
struct Reading {
    transcript: Option<TranscriptId>,
    query: Option<String>,
    from_line: Option<u64>,
    limit: Option<u64>,
}

/// The transcript to delete.
#[laravel::input]
struct TranscriptKey {
    #[validate(required)]
    transcript: TranscriptId,
}

/// A page of the recordings of every meeting.
#[laravel::input]
struct RecordingsPage {
    before: Option<RecordingId>,
}

/// A page of the transcripts of every meeting.
#[laravel::input]
struct TranscriptsPage {
    before_transcript: Option<TranscriptId>,
}

/// A page of the holder's calls.
#[laravel::input]
struct CallsPage {
    before: Option<MeetingId>,
}

/// The consent of an attendee to withdraw on their request.
#[laravel::input]
struct OnRequest {
    #[validate(required)]
    kind: String,
    #[validate(required)]
    attendee: String,
}

#[derive(Serialize)]
struct Transcripts {
    transcripts: Vec<ListedTranscript>,
}

/// A transcript in the list of all, with what tells one call from another: when it was, and who speaks.
#[derive(Serialize)]
struct ListedTranscript {
    transcript: TranscriptId,
    meeting: MeetingId,
    kind: MeetingKind,
    title: Option<String>,
    recorded_at: Timestamp,
    ended_at: Option<Timestamp>,
    state: crate::TranscriptStatus,
    speakers: Vec<String>,
}

#[derive(Serialize)]
struct Hits {
    hits: Vec<Hit>,
}

#[derive(Serialize)]
struct Hit {
    meeting: MeetingId,
    kind: MeetingKind,
    title: Option<String>,
    recorded_at: Timestamp,
    transcript: TranscriptId,
    line: i64,
    at: String,
    speaker: String,
    text: String,
}

#[derive(Serialize)]
struct Read<'a> {
    transcripts: Vec<TranscriptId>,
    transcript: &'a crate::Transcript,
    total: usize,
    lines: Vec<Said>,
}

#[derive(Serialize)]
struct Said {
    at: String,
    speaker: String,
    text: String,
}

#[derive(Serialize)]
struct Recordings {
    recordings: Vec<crate::KeptRecording>,
}

#[derive(Serialize)]
struct People {
    people: Vec<Person>,
}

/// Someone found, with the key the other tools name them by, such as `p:12`.
#[derive(Serialize)]
struct Person {
    key: String,
    name: String,
}

#[derive(Serialize)]
struct Listing {
    meetings: Vec<crate::Meeting>,
}

#[derive(Serialize)]
struct Calls {
    calls: Vec<crate::PlacedCall>,
}

#[derive(Serialize)]
struct Guests {
    guests: Vec<crate::Guest>,
}
