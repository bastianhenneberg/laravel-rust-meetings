//! The messages of the package's own errors, and the descriptions of its MCP tools, as English sentences.

laravel_rust_support::messages! {
    prefix = "meetings_";

    /// The error for text that isn't a person or an agent, `p:12` or `a:3`.
    MEMBER_INVALID = "Choose a person or an agent.";
    /// The error for text that isn't a person, an agent or a guest, `p:12`, `a:3` or `g:7`.
    ATTENDEE_INVALID = "Choose a person, an agent or a guest.";
    /// The error under `members` or `member` for someone the person may not invite, as the application's
    /// [`MeetingDirectory::reachable`](crate::MeetingDirectory::reachable) answers.
    MEMBER_UNREACHABLE = "Choose people and agents you may invite.";
    /// The error under `member` for a call to oneself.
    CALL_TO_ONESELF = "Choose someone else to call.";
    /// The error under `members` for more than [`MAX_INVITED_AT_ONCE`](crate::MAX_INVITED_AT_ONCE) people and agents
    /// invited at once.
    TOO_MANY_INVITED = "Invite at most 100 people and agents at a time.";
    /// The error under `context_id` for a record named by only its kind or only its key.
    CONTEXT_INCOMPLETE = "Give the kind and the key of the record together.";
    /// The error under `ends_at` for a meeting that would end before it starts.
    ENDS_BEFORE_START = "Choose an end after the start.";
    /// The error under `starts_at` for a meeting that would start more than
    /// [`MAX_MONTHS_AHEAD`](crate::MAX_MONTHS_AHEAD) from now.
    STARTS_TOO_LATE = "Choose a start at most 12 months from now.";
    /// The error under `ends_at` for a meeting that would end more than [`MAX_MEETING_HOURS`](crate::MAX_MEETING_HOURS)
    /// after its start.
    LASTS_TOO_LONG = "Choose an end at most 24 hours after the start.";
    /// The error under `name` for a guest's name that shows nothing, is longer than 80 characters or has a control
    /// character.
    GUEST_NAME_INVALID = "Enter your name, at most 80 characters.";
    /// The error under `consent` when a guest didn't agree to take part with their name, sound and picture.
    GUEST_CONSENT_REQUIRED = "Agree that your name, sound and picture are shared with the meeting.";
    /// The error under `valid_for_hours` for a guest link that would last less than an hour or longer than
    /// [`MAX_GUEST_LINK_HOURS`](crate::MAX_GUEST_LINK_HOURS).
    GUEST_LINK_DURATION = "A guest link lasts between 1 and 168 hours.";
    /// The error under `kind` for a consent that is neither to a recording nor to a transcript.
    CONSENT_KIND_INVALID = "Choose recording or transcript.";
    /// The error under `records` for a recording that asks neither for sound nor for a transcript.
    RECORDS_INVALID = "Choose sound, transcript or both.";
    /// The error under `query` for a search longer than 200 characters.
    QUERY_TOO_LONG = "Search for at most 200 characters.";
    /// The error under `q`, or under `name` of the tool `meeting_people`, for a search for a name that shows nothing,
    /// is longer than [`MAX_NAME_SEARCH_CHARS`](crate::MAX_NAME_SEARCH_CHARS) or has a control character.
    NAME_SEARCH_INVALID = "Search for a name of at most 100 characters.";
    /// The error under `answer` for an answer to a call that is neither accept nor decline.
    ANSWER_INVALID = "Choose accept or decline.";

    /// The refusal of a change only a host of the meeting may make.
    ONLY_HOSTS = "Only a host of this meeting can do that.";
    /// The refusal of a change of a meeting that has ended.
    MEETING_ENDED = "This meeting has ended.";
    /// The refusal of a join by someone who declined the call.
    CALL_DECLINED = "You declined this call.";
    /// The refusal of an answer to a call that was answered, missed or isn't one's own.
    CALL_NOT_RINGING = "This call isn't ringing for you any more.";
    /// The refusal of a guest link for a meeting that doesn't let guests in.
    GUESTS_NOT_ALLOWED = "This meeting doesn't let guests in.";
    /// The answer to a guest who asks to join before a host let them in.
    GUEST_WAITING = "A host hasn't let you in yet.";
    /// The answer to a guest a host turned away.
    GUEST_TURNED_AWAY = "A host didn't let you in.";
    /// The answer to a guest link that ran out.
    GUEST_LINK_EXPIRED = "This link has expired. Ask the host for a new one.";
    /// The refusal of a host who would take out the meeting's last host.
    LAST_HOST = "A meeting keeps at least one host.";

    /// The refusal of a recording in a meeting that was scheduled without, or of a call or a huddle.
    RECORDING_NOT_ALLOWED = "This meeting was scheduled without recording.";
    /// The answer to a recording on a media server that isn't set up to record.
    RECORDING_NOT_SET_UP = "Recording isn't possible right now.";
    /// The answer to a recording before anyone joined the meeting.
    MEETING_NOT_STARTED = "Nobody has joined this meeting yet.";
    /// The refusal to delete a recording that still runs.
    RECORDING_RUNNING = "Stop the recording before you delete it.";
    /// The answer to a transcript asked for when the application has no transcriber.
    TRANSCRIPTS_NOT_SET_UP = "Transcripts aren't possible right now.";
    /// The refusal to delete a transcript whose recording still runs.
    TRANSCRIPT_RUNNING = "Stop the recording before you delete its transcript.";

    /// The description of the MCP tool `meetings_list`.
    TOOL_MEETINGS_LIST = "Lists the meetings of the token's holder, the open ones, those that have ended, or those that run now, newest first.";
    /// The description of the MCP tool `meeting_get`.
    TOOL_MEETING_GET = "Shows a meeting with its participants and, to a host, its guests.";
    /// The description of the MCP tool `meeting_create`.
    TOOL_MEETING_CREATE = "Schedules a meeting with a title, a time and people or agents, or starts a huddle in a conversation.";
    /// The description of the MCP tool `meeting_call`.
    TOOL_MEETING_CALL = "Calls a person or an agent; the call rings for 45 seconds.";
    /// The description of the MCP tool `meeting_people`.
    TOOL_MEETING_PEOPLE = "Finds up to twenty people and agents by name whom you may invite or call, with the key to name them, such as p:12.";
    /// The description of the MCP tool `meeting_answer`.
    TOOL_MEETING_ANSWER = "Accepts or declines a call that rings for the token's holder.";
    /// The description of the MCP tool `meeting_invite`.
    TOOL_MEETING_INVITE = "Invites people and agents to a meeting, as a host.";
    /// The description of the MCP tool `meeting_message`.
    TOOL_MEETING_MESSAGE = "Writes in a meeting's chat, as a participant; a call's first message opens its chat.";
    /// The description of the MCP tool `meeting_remove`.
    TOOL_MEETING_REMOVE = "Takes a participant out of a meeting, as a host, or leaves it.";
    /// The description of the MCP tool `meeting_join_token`.
    TOOL_MEETING_JOIN_TOKEN = "Gives the media server's address and a token, valid for a minute, to join a meeting the holder takes part in.";
    /// The description of the MCP tool `meeting_end`.
    TOOL_MEETING_END = "Ends a meeting for everyone, as a host.";
    /// The description of the MCP tool `meeting_guest_link`.
    TOOL_MEETING_GUEST_LINK = "Gives a signed link that lets guests ask to join a meeting, as a host.";
    /// The description of the MCP tool `meeting_guests_list`.
    TOOL_MEETING_GUESTS_LIST = "Lists the guests of a meeting and whether they wait, were let in or turned away, as a host.";
    /// The description of the MCP tool `meeting_guest_admit`.
    TOOL_MEETING_GUEST_ADMIT = "Lets a waiting guest into a meeting, as a host.";
    /// The description of the MCP tool `meeting_guest_turn_away`.
    TOOL_MEETING_GUEST_TURN_AWAY = "Turns a waiting guest away, as a host.";
    /// The description of the MCP tool `meeting_recording_start`.
    TOOL_MEETING_RECORDING_START = "Starts recording a meeting, as a host, for its sound, a transcript or both: everyone in it is told and asked, and only those who consent are recorded.";
    /// The description of the MCP tool `meeting_recordings_list`.
    TOOL_MEETING_RECORDINGS_LIST = "Lists the kept recordings of a meeting the holder may listen to, or with the right to manage recordings those of every meeting, newest first; when each is deleted, and whose sound is in it.";
    /// The description of the MCP tool `meeting_recording_delete`.
    TOOL_MEETING_RECORDING_DELETE = "Deletes a recording with all its files, as a host or with the right to manage recordings.";
    /// The description of the MCP tool `meeting_recording_stop`.
    TOOL_MEETING_RECORDING_STOP = "Stops recording a meeting, as a host; the meeting goes on.";
    /// The description of the MCP tool `meeting_transcripts_search`.
    TOOL_MEETING_TRANSCRIPTS_SEARCH = "Searches the transcripts the holder may read, of every meeting, for words; newest first, each line with its meeting, time and speaker.";
    /// The description of the MCP tool `meeting_transcript_read`.
    TOOL_MEETING_TRANSCRIPT_READ = "Reads the transcripts of a meeting the holder may read: each line with its time from the start of the recording, its speaker and its words; with a query, only the lines that have the words.";
    /// The description of the MCP tool `meeting_transcript_delete`.
    TOOL_MEETING_TRANSCRIPT_DELETE = "Deletes a transcript with all its lines, as a host or with the right to manage recordings.";
    /// The description of the MCP tool `meeting_consent_give`.
    TOOL_MEETING_CONSENT_GIVE = "Gives the holder's consent to a recording or a transcript of a meeting.";
    /// The description of the MCP tool `meeting_consent_withdraw`.
    TOOL_MEETING_CONSENT_WITHDRAW = "Declines a recording or a transcript of a meeting for the holder, or withdraws the consent they gave; with an attendee, as a host, withdraws theirs on their request, which deletes what was recorded of them.";
}
