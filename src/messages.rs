//! The messages of the package's own errors, and the descriptions of its MCP tools, as English sentences.
//!
//! The English text is the key of its translation in `lang`, which the framework looks up with `lang::get!`.

/// The error for text that isn't a person or an agent, `p:12` or `a:3`.
pub const MEMBER_INVALID: &str = "Choose a person or an agent.";
/// The error for text that isn't a person, an agent or a guest, `p:12`, `a:3` or `g:7`.
pub const ATTENDEE_INVALID: &str = "Choose a person, an agent or a guest.";
/// The error under `members` or `member` for someone the person may not invite, as the application's
/// [`MeetingDirectory::reachable`](crate::MeetingDirectory::reachable) answers.
pub const MEMBER_UNREACHABLE: &str = "Choose people and agents you may invite.";
/// The error under `member` for a call to oneself.
pub const CALL_TO_ONESELF: &str = "Choose someone else to call.";
/// The error under `members` for more than [`MAX_INVITED_AT_ONCE`](crate::MAX_INVITED_AT_ONCE) people and agents
/// invited at once.
pub const TOO_MANY_INVITED: &str = "Invite at most 100 people and agents at a time.";
/// The error under `context_id` for a record named by only its kind or only its key.
pub const CONTEXT_INCOMPLETE: &str = "Give the kind and the key of the record together.";
/// The error under `ends_at` for a meeting that would end before it starts.
pub const ENDS_BEFORE_START: &str = "Choose an end after the start.";
/// The error under `starts_at` for a meeting that would start more than
/// [`MAX_MONTHS_AHEAD`](crate::MAX_MONTHS_AHEAD) from now.
pub const STARTS_TOO_LATE: &str = "Choose a start at most 12 months from now.";
/// The error under `ends_at` for a meeting that would end more than [`MAX_MEETING_HOURS`](crate::MAX_MEETING_HOURS)
/// after its start.
pub const LASTS_TOO_LONG: &str = "Choose an end at most 24 hours after the start.";
/// The error under `name` for a guest's name that shows nothing, is longer than 80 characters or has a control
/// character.
pub const GUEST_NAME_INVALID: &str = "Enter your name, at most 80 characters.";
/// The error under `consent` when a guest didn't agree to take part with their name, sound and picture.
pub const GUEST_CONSENT_REQUIRED: &str = "Agree that your name, sound and picture are shared with the meeting.";
/// The error under `valid_for_hours` for a guest link that would last less than an hour or longer than
/// [`MAX_GUEST_LINK_HOURS`](crate::MAX_GUEST_LINK_HOURS).
pub const GUEST_LINK_DURATION: &str = "A guest link lasts between 1 and 168 hours.";
/// The error under `kind` for a consent that is neither to a recording nor to a transcript.
pub const CONSENT_KIND_INVALID: &str = "Choose recording or transcript.";
/// The error under `records` for a recording that asks neither for sound nor for a transcript.
pub const RECORDS_INVALID: &str = "Choose sound, transcript or both.";
/// The error under `query` for a search longer than 200 characters.
pub const QUERY_TOO_LONG: &str = "Search for at most 200 characters.";
/// The error under `q`, or under `name` of the tool `meeting_people`, for a search for a name that shows nothing,
/// is longer than [`MAX_NAME_SEARCH_CHARS`](crate::MAX_NAME_SEARCH_CHARS) or has a control character.
pub const NAME_SEARCH_INVALID: &str = "Search for a name of at most 100 characters.";
/// The error under `answer` for an answer to a call that is neither accept nor decline.
pub const ANSWER_INVALID: &str = "Choose accept or decline.";

/// The refusal of a change only a host of the meeting may make.
pub const ONLY_HOSTS: &str = "Only a host of this meeting can do that.";
/// The refusal of `meeting_consent_give`, `meeting_join_token` and `meeting_guest_admit` to an agent at an entrance.
///
/// Consenting to a recording, joining the room under someone's name and letting guests in are that person's own.
pub const ONLY_THE_PERSON: &str = "Only the person themselves can do that, not an agent.";
/// The refusal of a change of a meeting that has ended.
pub const MEETING_ENDED: &str = "This meeting has ended.";
/// The refusal of a join by someone who declined the call.
pub const CALL_DECLINED: &str = "You declined this call.";
/// Joining while the application has their account switched off.
pub const ACCOUNT_SUSPENDED: &str = "Your account is switched off.";
/// The refusal of an answer to a call that was answered, missed or isn't one's own.
pub const CALL_NOT_RINGING: &str = "This call isn't ringing for you any more.";
/// The refusal of a guest link for a meeting that doesn't let guests in.
pub const GUESTS_NOT_ALLOWED: &str = "This meeting doesn't let guests in.";
/// The answer to a guest who asks to join before a host let them in.
pub const GUEST_WAITING: &str = "A host hasn't let you in yet.";
/// The answer to a guest a host turned away.
pub const GUEST_TURNED_AWAY: &str = "A host didn't let you in.";
/// The answer to a guest link that ran out.
pub const GUEST_LINK_EXPIRED: &str = "This link has expired. Ask the host for a new one.";
/// The refusal of a host who would take out the meeting's last host.
pub const LAST_HOST: &str = "A meeting keeps at least one host.";

/// The refusal of a recording in a meeting that was scheduled without.
pub const RECORDING_NOT_ALLOWED: &str = "This meeting was scheduled without recording.";
/// The refusal of a recording in a call or a huddle that can't be recorded, as the application doesn't let them be.
pub const CONVERSATION_NOT_RECORDED: &str = "This conversation can't be recorded.";
/// The refusal to download or delete a recording or a transcript of a call or a huddle by someone who didn't start it.
pub const ONLY_WHO_STARTED_IT: &str = "Only whoever started this recording can do that.";
/// The refusal to start or stop recording a call or a huddle by someone who neither may record nor hosts it.
pub const ONLY_WHO_RECORDS: &str = "Only someone who may record can do that.";
/// The answer to a recording of a call or a huddle by someone who isn't in its room.
pub const NOT_IN_THE_ROOM: &str = "Join the room before you record.";
/// The answer to a recording on a media server that isn't set up to record.
pub const RECORDING_NOT_SET_UP: &str = "Recording isn't possible right now.";
/// The answer to a recording before anyone joined the meeting.
pub const MEETING_NOT_STARTED: &str = "Nobody has joined this meeting yet.";
/// The refusal to let a call or a huddle be recorded, or not, by its host.
pub const ONLY_IF_SCHEDULED: &str = "Only a scheduled meeting lets you change whether it may be recorded.";
/// The refusal to let a meeting be recorded no more once it was.
pub const RECORDED_ALREADY: &str =
    "This meeting has been recorded. You can only turn recording off once nothing recorded is kept any more.";
/// The answer to a second recording while one runs, whose starter has no name any more.
pub const RECORDING_RUNS: &str = "A recording is already running.";
/// The answer to a second recording while one runs, with who started it.
pub const RECORDING_RUNS_BY: &str = "A recording is already running, started by :name.";
/// The refusal to delete a recording that still runs.
pub const RECORDING_RUNNING: &str = "Stop the recording before you delete it.";
/// The answer to a transcript asked for when the application has no transcriber.
pub const TRANSCRIPTS_NOT_SET_UP: &str = "Transcripts aren't possible right now.";
/// The refusal to delete a transcript whose recording still runs.
pub const TRANSCRIPT_RUNNING: &str = "Stop the recording before you delete its transcript.";

/// The description of the MCP tool `meetings_list`.
pub const TOOL_MEETINGS_LIST: &str = "Lists the meetings of the token's holder, the open ones, those that have ended, or those that run now, newest first.";
/// The description of the MCP tool `meeting_get`.
pub const TOOL_MEETING_GET: &str = "Shows a meeting with its participants and, to a host, its guests.";
/// The description of the MCP tool `meeting_create`.
pub const TOOL_MEETING_CREATE: &str =
    "Schedules a meeting with a title, a time and people or agents, or starts a huddle in a conversation.";
/// The description of the MCP tool `meeting_call`.
pub const TOOL_MEETING_CALL: &str = "Calls a person or an agent; the call rings for 45 seconds.";
/// The description of the MCP tool `meeting_calls_list`.
pub const TOOL_MEETING_CALLS_LIST: &str = "Lists your calls, the newest first: whom you called or who called you, how it went, and which you missed and haven't seen.";
/// The description of the MCP tool `meeting_calls_seen`.
pub const TOOL_MEETING_CALLS_SEEN: &str =
    "Notes that you saw which calls you missed, so that they are no longer counted as new.";
/// The description of the MCP tool `meeting_settings_get`.
pub const TOOL_MEETING_SETTINGS_GET: &str =
    "Shows what you set for yourself in meetings, such as whether a call plays a sound.";
/// The description of the MCP tool `meeting_settings_update`.
pub const TOOL_MEETING_SETTINGS_UPDATE: &str =
    "Changes what you set for yourself in meetings, such as whether a call plays a sound.";
/// The description of the MCP tool `meeting_people`.
pub const TOOL_MEETING_PEOPLE: &str = "Finds up to twenty people and agents by name whom you may invite or call, with the key to name them, such as p:12.";
/// The description of the MCP tool `meeting_answer`.
pub const TOOL_MEETING_ANSWER: &str = "Accepts or declines a call that rings for the token's holder.";
/// The description of the MCP tool `meeting_invite`.
pub const TOOL_MEETING_INVITE: &str = "Invites people and agents to a meeting, as a host.";
/// The description of the MCP tool `meeting_message`.
pub const TOOL_MEETING_MESSAGE: &str =
    "Writes in a meeting's chat, as a participant; a call's first message opens its chat.";
/// The description of the MCP tool `meeting_remove`.
pub const TOOL_MEETING_REMOVE: &str = "Takes a participant out of a meeting, as a host, or leaves it.";
/// The description of the MCP tool `meeting_join_token`.
pub const TOOL_MEETING_JOIN_TOKEN: &str =
    "Gives the media server's address and a token, valid for a minute, to join a meeting the holder takes part in.";
/// The description of the MCP tool `meeting_hang_up`.
pub const TOOL_MEETING_HANG_UP: &str =
    "Hangs up a call the holder takes part in: a call between two ends for both, one with more people goes on.";
/// The description of the MCP tool `meeting_end`.
pub const TOOL_MEETING_END: &str = "Ends a meeting for everyone, as a host.";
/// The description of the MCP tool `meeting_guest_link`.
pub const TOOL_MEETING_GUEST_LINK: &str = "Gives a signed link that lets guests ask to join a meeting, as a host.";
/// The description of the MCP tool `meeting_guests_list`.
pub const TOOL_MEETING_GUESTS_LIST: &str =
    "Lists the guests of a meeting and whether they wait, were let in or turned away, as a host.";
/// The description of the MCP tool `meeting_guest_admit`.
pub const TOOL_MEETING_GUEST_ADMIT: &str = "Lets a waiting guest into a meeting, as a host.";
/// The description of the MCP tool `meeting_guest_turn_away`.
pub const TOOL_MEETING_GUEST_TURN_AWAY: &str = "Turns a waiting guest away, as a host.";
/// The description of the MCP tool `meeting_recording_allow`.
pub const TOOL_MEETING_RECORDING_ALLOW: &str = "Lets a scheduled meeting be recorded, as a host, also while it runs, or with allowed: false no more, as long as nothing of it was recorded. It starts no recording, and everyone still decides for themselves.";
/// The description of the MCP tool `meeting_recording_start`.
pub const TOOL_MEETING_RECORDING_START: &str = "Starts recording a meeting, as a host, or a call or a huddle the holder is in the room of, for its sound, a transcript or both: everyone in it is told and asked, and only those who consent are recorded.";
/// The description of the MCP tool `meeting_recordings_list`.
pub const TOOL_MEETING_RECORDINGS_LIST: &str = "Lists the kept recordings of a meeting the holder may listen to, or with the right to manage recordings those of every meeting, newest first; when each is deleted, and whose sound is in it.";
/// The description of the MCP tool `meeting_recording_delete`.
pub const TOOL_MEETING_RECORDING_DELETE: &str = "Deletes a recording with all its files, as a host, as whoever started it in a call or a huddle, or with the right to manage recordings.";
/// The description of the MCP tool `meeting_recording_stop`.
pub const TOOL_MEETING_RECORDING_STOP: &str =
    "Stops recording a meeting, as a host, or a call or a huddle, with the right to record; it goes on.";
/// The description of the MCP tool `meeting_transcripts_search`.
pub const TOOL_MEETING_TRANSCRIPTS_SEARCH: &str = "Searches the transcripts the holder may read, of every meeting, for words; newest first, each line with its meeting, what kind it is, when it was recorded, its time and speaker.";
/// The description of the MCP tool `meeting_transcripts_list`.
pub const TOOL_MEETING_TRANSCRIPTS_LIST: &str = "Lists the transcripts the holder may read, of every meeting, call and huddle, newest first: what kind it is, when it was recorded, and who speaks in it.";
/// The description of the MCP tool `meeting_transcript_read`.
pub const TOOL_MEETING_TRANSCRIPT_READ: &str = "Reads the transcripts of a meeting the holder may read: each line with its time from the start of the recording, its speaker and its words; with a query, only the lines that have the words.";
/// The description of the MCP tool `meeting_transcript_delete`.
pub const TOOL_MEETING_TRANSCRIPT_DELETE: &str = "Deletes a transcript with all its lines, as a host, as whoever started its recording in a call or a huddle, or with the right to manage recordings.";
/// The description of the MCP tool `meeting_consent_give`.
pub const TOOL_MEETING_CONSENT_GIVE: &str = "Gives the holder's consent to a recording or a transcript of a meeting.";
/// The description of the MCP tool `meeting_consent_withdraw`.
pub const TOOL_MEETING_CONSENT_WITHDRAW: &str = "Declines a recording or a transcript of a meeting for the holder, or withdraws the consent they gave; with an attendee, as a host or whoever recorded the call or the huddle, withdraws theirs on their request, which deletes what was recorded of them.";
