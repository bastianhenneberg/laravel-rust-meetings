//! The meetings' pages for a browser: the list, the meeting before its room, the room with the meeting's chat beside
//! it, and the lobby of a guest. What a page does from there, such as joining or inviting, it asks the routes for as
//! JSON.

use laravel::prelude::*;
use laravel_rust_chat::{Embedded, Member, Profiled};
use laravel_rust_wayfinder::Deferred;
use serde::Serialize;

use super::meetings::{CallsQuery, ListQuery, application, listed};
use super::transcripts::SearchQuery;
use crate::kept::RecordedMeeting;
use crate::media::Media;
use crate::{
    KeptRecording, Meeting, MeetingAbility, MeetingAccount, MeetingId, MeetingRoutesUser, MeetingSettings, PlacedCall,
    Present, RecordingId, Shelf, Transcript, TranscriptHit,
};

/// `GET /`: the page of the user's meetings on the shelf the query names; as JSON, the meetings alone.
pub(crate) async fn index<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Query(asked): Query<ListQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let me = MeetingAccount::member(&*user);
    let meetings = listed(me, &asked).await?;
    if request.wants_json() {
        return Ok(Json(meetings).into_response());
    }
    let mut named: Vec<Member> = meetings.iter().map(|meeting| meeting.created_by).collect();
    named.sort_unstable();
    named.dedup();
    Ok(IndexPage {
        me,
        shelf: asked.shelf(),
        people: laravel_rust_chat::profiled(&named).await?,
        meetings,
        abilities: abilities_of(&*user).await?,
        people_url: route!(super::meetings::people::<U>)?,
        base: route!(index::<U>)?,
    }
    .render()
    .into_response())
}

/// `GET /calls`: the page of the user's calls; as JSON, the calls alone.
pub(crate) async fn calls<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Query(CallsQuery { before }): Query<CallsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let me = MeetingAccount::member(&*user);
    let calls = crate::calls_of(me, before).await?;
    if request.wants_json() {
        return Ok(Json(calls).into_response());
    }
    let mut others: Vec<Member> = calls.iter().filter_map(|call| call.other).collect();
    others.sort_unstable();
    others.dedup();
    Ok(CallsPage {
        me,
        people: laravel_rust_chat::profiled(&others).await?,
        more: calls.len() as u64 == crate::PER_PAGE,
        calls,
        settings: crate::settings_of(me).await?,
        people_url: route!(super::meetings::people::<U>)?,
        base: route!(index::<U>)?,
    }
    .render()
    .into_response())
}

/// `GET /{meeting}`: the meeting before its room, where the user checks camera and microphone, and a host invites,
/// lets guests in and ends it; as JSON, the meeting as without the feature `ui`.
pub(crate) async fn show<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<Response> {
    let present = crate::meeting(id, &*user).await?;
    if request.wants_json() {
        return Ok(Json(present).into_response());
    }
    let reach = crate::kept::reach_as(present.meeting.kind, present.role, &*user).await?;
    let allows_recording = present.meeting.allows_recording;
    Ok(ShowPage {
        me: MeetingAccount::member(&*user),
        recordings: Deferred::new(async move || {
            if allows_recording {
                crate::kept::recordings_in(id, reach).await
            } else {
                Ok(Vec::new())
            }
        }),
        transcripts: Deferred::new(async move || {
            if allows_recording {
                crate::transcripts::transcripts_in(id, reach).await
            } else {
                Ok(Vec::new())
            }
        }),
        can_transcribe: crate::transcribing::is_set_up().await?,
        people: people_of(&present).await?,
        present,
        abilities: abilities_of(&*user).await?,
        people_url: route!(super::meetings::people::<U>)?,
        base: route!(index::<U>)?,
        privacy_notice_url: application().await?.privacy_notice(),
    }
    .render()
    .into_response())
}

/// `GET /{meeting}/room`: the room, and beside it the meeting's chat, which comes right after the page: a huddle's is
/// the conversation it runs in, a scheduled meeting's or a call's the group of its participants. The room of a meeting
/// that ended sends its members to the meeting's page, which says so: a tab left open, a reload or a bookmark.
pub(crate) async fn room<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Response> {
    let present = crate::meeting(id, &*user).await?;
    if present.meeting.has_ended() {
        return Ok(redirect!(show::<U>, id).into_response());
    }
    let abilities = abilities_of(&*user).await?;
    // Who may not write in it gets no chat beside the videos.
    let conversation = present
        .meeting
        .conversation_id
        .filter(|_| abilities.contains(&MeetingAbility::Chat));
    let me = MeetingAccount::member(&*user);
    Ok(RoomPage {
        me,
        can_transcribe: crate::transcribing::is_set_up().await?,
        people: people_of(&present).await?,
        present,
        abilities,
        base: route!(index::<U>)?,
        privacy_notice_url: application().await?.privacy_notice(),
        chat: Deferred::new(async move || match conversation {
            Some(conversation) => in_chat::<U>(me, conversation).await,
            None => Ok(None),
        })
        .rescue(),
    }
    .render()
    .into_response())
}

/// The conversation for `me`, or nothing when they aren't in it, such as after they left the meeting's group.
async fn in_chat<U: MeetingRoutesUser>(
    me: Member,
    conversation: laravel_rust_chat::ConversationId,
) -> laravel::Result<Option<Embedded>> {
    let Some(reader) = U::account(me).await? else {
        return Ok(None);
    };
    match laravel_rust_chat::embedded::<U>(&reader, conversation).await {
        Ok(embedded) => Ok(Some(embedded)),
        Err(refused) if refused.status() == StatusCode::NOT_FOUND => Ok(None),
        Err(failed) => Err(failed),
    }
}

/// Why a guest's lobby lets no one in any more.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingLobbyClosed"))]
pub(crate) enum LobbyClosed {
    /// The meeting ended.
    Ended,
    /// The guest link ran out.
    Expired,
}

/// What a guest sees of the meeting they came to: its title, none of who set it up or its chat.
#[derive(Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingForGuests"))]
struct ForGuests {
    /// The meeting's title.
    title: Option<String>,
    /// Whether it may be recorded, with the guest's own consent.
    allows_recording: bool,
    /// Whether a recording may write down what is said, with the guest's own consent.
    can_transcribe: bool,
}

/// The lobby of `meeting`, where a guest gives their name and waits until a host lets them in, then the room; or, when
/// it is `closed`, why not, with the status that says so. A link that ran out shows no meeting.
pub(crate) async fn guest(
    meeting: Option<Meeting>,
    request: &Request,
    closed: Option<LobbyClosed>,
) -> laravel::Result<Response> {
    let status = match closed {
        None => StatusCode::OK,
        Some(LobbyClosed::Ended) => StatusCode::CONFLICT,
        Some(LobbyClosed::Expired) => StatusCode::GONE,
    };
    let can_transcribe = crate::transcribing::is_set_up().await?;
    let mut response = GuestPage {
        arrive_url: request.full_url(),
        meeting: meeting.map(|meeting| ForGuests {
            title: meeting.title,
            allows_recording: meeting.allows_recording,
            can_transcribe: meeting.allows_recording && can_transcribe,
        }),
        closed,
        privacy_notice_url: application().await?.privacy_notice(),
    }
    .render()
    .into_response();
    *response.status_mut() = status;
    Ok(response)
}

/// The participants of `present`, as the application shows them.
async fn people_of(present: &Present) -> laravel::Result<Vec<Profiled>> {
    let members: Vec<Member> = present
        .participants
        .iter()
        .map(|participant| participant.member)
        .collect();
    laravel_rust_chat::profiled(&members).await
}

/// `GET /recordings`: a page of the recordings of every meeting, the newest first, for whoever
/// [may manage recordings](MeetingAbility::ManageRecordings); as JSON, the recordings alone.
pub(crate) async fn recordings<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Query(RecordingsQuery { before }): Query<RecordingsQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let recordings = crate::all_recordings(&*user, before).await?;
    if request.wants_json() {
        return Ok(Json(recordings).into_response());
    }
    let ids: Vec<MeetingId> = recordings.iter().map(|recording| recording.meeting_id).collect();
    let mut recorded: Vec<Member> = recordings
        .iter()
        .flat_map(|recording| &recording.recorded)
        .filter_map(|attendee| match attendee {
            crate::Attendee::Member(member) => Some(*member),
            crate::Attendee::Guest(_) => None,
        })
        .collect();
    recorded.sort_unstable();
    recorded.dedup();
    Ok(RecordingsPage {
        people: laravel_rust_chat::profiled(&recorded).await?,
        meetings: crate::kept::titles_of(ids).await?,
        more: recordings.len() as u64 == crate::RECORDINGS_PER_PAGE,
        recordings,
        base: route!(index::<U>)?,
    }
    .render()
    .into_response())
}

/// `GET /transcripts`: the transcripts of every meeting the user may read, the newest first; with `?q=`, the lines of
/// them that have the words. As JSON, the lines it found alone.
pub(crate) async fn transcripts<U: MeetingRoutesUser>(
    user: Authenticated<U>,
    Query(SearchQuery { q, before }): Query<SearchQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let query = q.unwrap_or_default();
    let hits = crate::search_transcripts(&*user, &query, before).await?;
    if request.wants_json() {
        return Ok(Json(hits).into_response());
    }
    // Without words, `before` is the last transcript of the page before; with them, the last line.
    let transcripts = if query.trim().is_empty() {
        crate::all_transcripts(&*user, before.map(crate::TranscriptId::new)).await?
    } else {
        Vec::new()
    };
    let mut ids: Vec<MeetingId> = transcripts
        .iter()
        .map(|transcript| transcript.meeting_id)
        .chain(hits.iter().map(|hit| hit.meeting_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(TranscriptsPage {
        meetings: crate::kept::titles_of(ids).await?,
        more: hits.len() as u64 == crate::TRANSCRIPT_HITS_PER_PAGE
            || transcripts.len() as u64 == crate::TRANSCRIPTS_PER_PAGE,
        query,
        hits,
        transcripts,
        base: route!(index::<U>)?,
    }
    .render()
    .into_response())
}

/// Which page of the recordings of every meeting.
#[laravel::query]
pub(crate) struct RecordingsQuery {
    /// The last recording of the page before.
    before: Option<RecordingId>,
}

/// What `user` may do besides using meetings, as the pages offer it.
///
/// Recording is offered only on a media server that is set up for it.
async fn abilities_of(user: &impl MeetingAccount) -> laravel::Result<Vec<MeetingAbility>> {
    use MeetingAbility::{Chat, InviteGuests, ManageRecordings, Moderate, Record, Schedule};

    let mut abilities = Vec::new();
    for ability in [Schedule, InviteGuests, Moderate, Record, Chat, ManageRecordings] {
        if ability == Record && !laravel::resolve::<Media>().await?.can_record() {
            continue;
        }
        if user.may(ability).await? {
            abilities.push(ability);
        }
    }
    Ok(abilities)
}

/// The user's meetings.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Index")]
struct IndexPage {
    /// Who reads.
    me: Member,
    /// Which meetings: the open ones, the past ones, or those that run now.
    shelf: Shelf,
    /// A page of them, the newest first.
    meetings: Vec<Meeting>,
    /// Who created them, as the application shows them.
    people: Vec<Profiled>,
    /// What the reader may do besides using meetings.
    abilities: Vec<MeetingAbility>,
    /// Where the page finds people and agents to invite.
    people_url: String,
    /// Where the meetings' routes are, which the page's requests start with.
    base: String,
}

/// The user's calls.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Calls")]
struct CallsPage {
    /// Who reads.
    me: Member,
    /// A page of them, the newest first.
    calls: Vec<PlacedCall>,
    /// Whom they called and who called them, as the application shows them.
    people: Vec<Profiled>,
    /// Whether there are older ones.
    more: bool,
    /// What the reader set for themselves.
    settings: MeetingSettings,
    /// Where the page finds people and agents to call.
    people_url: String,
    /// Where the meetings' routes are, which the page's requests start with.
    base: String,
}

/// A meeting before its room.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Show")]
struct ShowPage {
    /// Who reads.
    me: Member,
    /// The meeting, its participants, and its guests for a host.
    present: Present,
    /// The participants, as the application shows them.
    people: Vec<Profiled>,
    /// What the reader may do besides using meetings.
    abilities: Vec<MeetingAbility>,
    /// Where the page finds people and agents to invite.
    people_url: String,
    /// Where the meetings' routes are.
    base: String,
    /// The application's privacy notice, when it has one.
    privacy_notice_url: Option<String>,
    /// The recordings the reader may listen to, the newest first; after the page.
    recordings: Deferred<Vec<KeptRecording>>,
    /// The transcripts the reader may read, the newest first, without their lines; after the page.
    transcripts: Deferred<Vec<Transcript>>,
    /// Whether a recording may ask for a transcript: the application has a transcriber.
    can_transcribe: bool,
}

/// A meeting's room.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Room")]
struct RoomPage {
    /// Who joins.
    me: Member,
    /// Whether a host may ask for a transcript when they start recording: the application has a transcriber.
    can_transcribe: bool,
    /// The meeting, its participants, and its guests for a host.
    present: Present,
    /// The participants, as the application shows them.
    people: Vec<Profiled>,
    /// What the reader may do besides using meetings.
    abilities: Vec<MeetingAbility>,
    /// Where the meetings' routes are.
    base: String,
    /// The application's privacy notice, when it has one.
    privacy_notice_url: Option<String>,
    /// The meeting's chat, when it has one the reader is in.
    chat: Deferred<Option<Embedded>>,
}

/// The recordings of every meeting, for whoever manages them.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Recordings")]
struct RecordingsPage {
    /// A page of them, the newest first.
    recordings: Vec<KeptRecording>,
    /// Their meetings, by what the page shows of them.
    meetings: Vec<RecordedMeeting>,
    /// Who is recorded in them, as the application shows them.
    people: Vec<Profiled>,
    /// Whether there are older ones.
    more: bool,
    /// Where the meetings' routes are.
    base: String,
}

/// The transcripts of every meeting the reader may read, and a search through them.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Transcripts")]
struct TranscriptsPage {
    /// The words searched for; empty for none.
    query: String,
    /// The lines that have them, the newest first.
    hits: Vec<TranscriptHit>,
    /// Whether there are more: lines that have the words, or without words, older transcripts.
    more: bool,
    /// Without words, the newest transcripts, without their lines.
    transcripts: Vec<Transcript>,
    /// The meetings of both, by what the page shows of them.
    meetings: Vec<RecordedMeeting>,
    /// Where the meetings' routes are.
    base: String,
}

/// A guest's lobby.
#[derive(laravel_rust_wayfinder::Page)]
#[page("vendor/meetings/Guest")]
struct GuestPage {
    /// The meeting the link leads to, unless the link ran out.
    meeting: Option<ForGuests>,
    /// The signed address the guest came by, where they ask to join.
    arrive_url: String,
    /// Why the lobby lets no one in, when it doesn't.
    closed: Option<LobbyClosed>,
    /// The application's privacy notice, when it has one.
    privacy_notice_url: Option<String>,
}
