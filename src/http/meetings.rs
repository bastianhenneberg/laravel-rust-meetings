//! The routes of signed-in accounts: their meetings, joining, calls, participants, guests and consents.
//!
//! The functions after each handler do what the route does for an account, so that the MCP tools do the same.

use laravel::db::{self, col};
use laravel::http::{Created, NoContent};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Body, Context, ConversationId, Member, Message, Profiled, Title};
use serde::Serialize;

use crate::application::Application;
use crate::attending::{hosting, participant};
use crate::http::guests::{GuestLink, guest_link};
use crate::http::{consent_kind, members_of, parsed};
use crate::messages::{ANSWER_INVALID, CALL_TO_ONESELF, CONTEXT_INCOMPLETE, RECORDS_INVALID};
use crate::refused::invalid;
use crate::rows::MeetingRow;
use crate::{
    Attendee, CallAnswer, Guest, GuestId, Joined, Meeting, MeetingAbility, MeetingAccount, MeetingId, MeetingSettings,
    MeetingUser, NameSearch, NewMeeting, Recording, Records, Shelf, Started,
};

/// Which meetings of the list: the open ones, the past ones or those that run now, and before which.
#[laravel::query]
pub(crate) struct ListQuery {
    /// `open`, `past` or `running`.
    #[default]
    shelf: Shelf,
    /// The last meeting of the page before.
    before: Option<MeetingId>,
}

impl ListQuery {
    /// Which shelf it asks for.
    #[cfg(feature = "ui")]
    pub(crate) const fn shelf(&self) -> Shelf {
        self.shelf
    }
}

/// `GET /`: a page of the user's meetings, the newest first.
#[cfg(not(feature = "ui"))]
pub(crate) async fn index<U: MeetingUser>(
    user: Authenticated<U>,
    Query(asked): Query<ListQuery>,
) -> laravel::Result<Json<Vec<Meeting>>> {
    Ok(Json(listed(user.member(), &asked).await?))
}

pub(crate) async fn listed(member: Member, asked: &ListQuery) -> laravel::Result<Vec<Meeting>> {
    crate::meetings_of(member, asked.shelf, asked.before).await
}

/// A meeting to schedule.
#[laravel::input]
pub(crate) struct NewMeetingInput {
    /// Its title.
    #[validate(required)]
    title: String,
    /// When it is planned to start.
    starts_at: Option<Timestamp>,
    /// When it is planned to end.
    ends_at: Option<Timestamp>,
    /// Whom it invites besides the user, such as `p:12`.
    members: Option<Vec<String>>,
    /// The kind of the record it belongs to, such as `project`.
    context_kind: Option<String>,
    /// The key of the record it belongs to.
    context_id: Option<i64>,
    /// Whether its hosts may hand out guest links.
    allows_guests: Option<bool>,
    /// Whether its hosts may record it, which takes the right to record.
    allows_recording: Option<bool>,
}

/// `POST /`: schedules a meeting the user hosts.
pub(crate) async fn store<U: MeetingUser>(
    user: Authenticated<U>,
    request: Request,
) -> laravel::Result<Created<Meeting>> {
    Ok(Created(scheduled(&*user, request.parse()?).await?))
}

pub(crate) async fn scheduled(account: &impl MeetingAccount, input: NewMeetingInput) -> laravel::Result<Meeting> {
    let by = account.member();
    let mut meeting = NewMeeting::titled(parsed("title", Title::parse(&input.title))?);
    if let Some(starts_at) = input.starts_at {
        meeting = meeting.at(starts_at, input.ends_at);
    }
    let members = members_of("members", input.members.as_deref().unwrap_or_default())?;
    application().await?.check_reachable("members", by, &members).await?;
    meeting = meeting.with_members(members);
    match (input.context_kind.as_deref(), input.context_id) {
        (Some(kind), Some(id)) => meeting = meeting.of(parsed("context_kind", Context::new(kind, id))?),
        (None, None) => {}
        _ => return Err(invalid("context_id", CONTEXT_INCOMPLETE)),
    }
    if input.allows_guests == Some(true) {
        meeting = meeting.letting_guests_in();
    }
    if input.allows_recording == Some(true) {
        laravel::abort_unless(account.may(MeetingAbility::Record).await?, 403)?;
        meeting = meeting.allowing_recording();
    }
    crate::schedule(by, meeting).await
}

/// The conversation to start a huddle in.
#[laravel::input]
pub(crate) struct HuddleInput {
    #[validate(required)]
    conversation: ConversationId,
}

/// `POST /huddles`: starts a huddle in a conversation of the user, or takes them into the one that runs there.
pub(crate) async fn store_huddle<U: MeetingUser>(
    user: Authenticated<U>,
    request: Request,
) -> laravel::Result<Response> {
    let started = huddle(&*user, request.parse()?).await?;
    Ok(if started.is_new {
        Created(started).into_response()
    } else {
        Json(started).into_response()
    })
}

pub(crate) async fn huddle(account: &impl MeetingAccount, input: HuddleInput) -> laravel::Result<Started> {
    crate::start_huddle(input.conversation, account.member()).await
}

/// Whom to call.
#[laravel::input]
pub(crate) struct CallInput {
    /// Such as `p:12`.
    #[validate(required)]
    member: String,
}

/// `POST /calls`: calls a person or an agent.
pub(crate) async fn store_call<U: MeetingUser>(
    user: Authenticated<U>,
    request: Request,
) -> laravel::Result<Created<Meeting>> {
    Ok(Created(called(&*user, request.parse()?).await?))
}

pub(crate) async fn called(account: &impl MeetingAccount, input: CallInput) -> laravel::Result<Meeting> {
    let by = account.member();
    let callee = parsed("member", input.member.parse::<Member>())?;
    if callee == by {
        return Err(invalid("member", CALL_TO_ONESELF));
    }
    application().await?.check_reachable("member", by, &[callee]).await?;
    crate::call(by, callee).await
}

/// Which calls of the list: those before the call `before`.
#[laravel::query]
pub(crate) struct CallsQuery {
    /// The last call of the page before.
    pub(crate) before: Option<MeetingId>,
}

/// `GET /calls`: a page of the user's calls, the newest first.
#[cfg(not(feature = "ui"))]
pub(crate) async fn calls<U: MeetingUser>(
    user: Authenticated<U>,
    Query(CallsQuery { before }): Query<CallsQuery>,
) -> laravel::Result<Json<Vec<crate::PlacedCall>>> {
    Ok(Json(crate::calls_of(user.member(), before).await?))
}

/// `POST /calls/seen`: the user saw which calls they missed.
pub(crate) async fn store_calls_seen<U: MeetingUser>(user: Authenticated<U>) -> laravel::Result<NoContent> {
    crate::see_missed_calls(user.member()).await?;
    Ok(NoContent)
}

/// `GET /settings`: what the user set for themselves.
pub(crate) async fn settings<U: MeetingUser>(user: Authenticated<U>) -> laravel::Result<Json<MeetingSettings>> {
    Ok(Json(crate::settings_of(user.member()).await?))
}

/// What the user sets for themselves.
#[laravel::input]
pub(crate) struct SettingsInput {
    /// Whether a call that rings for them plays a sound.
    #[validate(required)]
    ring_sound: bool,
}

/// `PUT /settings`: changes what the user set for themselves.
pub(crate) async fn update_settings<U: MeetingUser>(
    user: Authenticated<U>,
    request: Request,
) -> laravel::Result<NoContent> {
    settings_changed(user.member(), request.parse()?).await?;
    Ok(NoContent)
}

pub(crate) async fn settings_changed(member: Member, input: SettingsInput) -> laravel::Result<()> {
    let settings = MeetingSettings::default().with_ring_sound(input.ring_sound);
    crate::change_settings(member, settings).await
}

/// Whom to find.
#[laravel::query]
pub(crate) struct PeopleQuery {
    #[default]
    q: String,
}

/// `GET /people?q=`: up to twenty people and agents whose names match, whom the user may invite or call.
pub(crate) async fn people<U: MeetingUser>(
    user: Authenticated<U>,
    Query(PeopleQuery { q }): Query<PeopleQuery>,
) -> laravel::Result<Json<Vec<Profiled>>> {
    Ok(Json(crate::find_people(&*user, &name_search("q", &q)?).await?))
}

/// The search for `text`; a validation error under `field` for text that is no [`NameSearch`].
pub(crate) fn name_search(field: &str, text: &str) -> laravel::Result<NameSearch> {
    NameSearch::parse(text).map_err(|error| invalid(field, &error.to_string()))
}

/// `GET /{meeting}`: the meeting with its participants, and its guests for a host.
#[cfg(not(feature = "ui"))]
pub(crate) async fn show<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<crate::Present>> {
    Ok(Json(crate::meeting(id, &*user).await?))
}

/// `POST /{meeting}/token`: the media server's address and a token for the user to join.
pub(crate) async fn store_token<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<Joined>> {
    Ok(Json(crate::join(id, &*user).await?))
}

/// How a call is answered.
#[laravel::input]
pub(crate) struct AnswerInput {
    /// `accept` or `decline`.
    #[validate(required)]
    answer: String,
}

/// `PUT /{meeting}/answer`: accepts or declines a call that rings for the user.
pub(crate) async fn update_answer<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<NoContent> {
    taking_part(id, user.member()).await?;
    answered(id, user.member(), request.parse()?).await?;
    Ok(NoContent)
}

pub(crate) async fn answered(id: MeetingId, member: Member, input: AnswerInput) -> laravel::Result<()> {
    let answer = match input.answer.as_str() {
        "accept" => CallAnswer::Accept,
        "decline" => CallAnswer::Decline,
        _ => return Err(invalid("answer", ANSWER_INVALID)),
    };
    crate::answer_call(id, member, answer).await
}

/// Whom to invite.
#[laravel::input]
pub(crate) struct MembersInput {
    /// Such as `p:12`.
    #[validate(required)]
    members: Vec<String>,
}

/// Who was invited now.
#[derive(Serialize)]
pub(crate) struct InvitedNow {
    invited: Vec<Member>,
}

/// `POST /{meeting}/participants`: invites people and agents, as a host.
pub(crate) async fn store_participants<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<Json<InvitedNow>> {
    hosts(id, &*user).await?;
    Ok(Json(invited(id, &*user, request.parse()?).await?))
}

pub(crate) async fn invited(
    id: MeetingId,
    account: &impl MeetingAccount,
    input: MembersInput,
) -> laravel::Result<InvitedNow> {
    let members = members_of("members", &input.members)?;
    application()
        .await?
        .check_reachable("members", account.member(), &members)
        .await?;
    Ok(InvitedNow {
        invited: crate::invite(id, account, &members).await?,
    })
}

/// What to write in the meeting's chat.
#[laravel::input]
pub(crate) struct MessageInput {
    /// The text, as the chat takes it.
    #[validate(required)]
    body: String,
}

/// `POST /{meeting}/messages`: writes in the meeting's chat, as a participant; a call's first message opens it.
pub(crate) async fn store_message<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<Created<Message>> {
    taking_part(id, user.member()).await?;
    Ok(Created(written(id, user.member(), request.parse()?).await?))
}

pub(crate) async fn written(id: MeetingId, by: Member, input: MessageInput) -> laravel::Result<Message> {
    let body = parsed("body", Body::parse(&input.body))?;
    Ok(crate::send_message(id, by, body).await?.message)
}

/// `DELETE /{meeting}/participants/{member}`: takes a participant out, as a host, or leaves.
pub(crate) async fn destroy_participant<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, member)): Params<(MeetingId, String)>,
) -> laravel::Result<NoContent> {
    taking_part(id, user.member()).await?;
    let member = member.parse::<Member>().ok().or_abort(404)?;
    crate::remove(id, &*user, member).await?;
    Ok(NoContent)
}

/// What hanging up came to.
#[derive(Serialize)]
pub(crate) struct HungUp {
    /// Whether the call is over; it goes on where more than two take part.
    ended: bool,
}

/// `POST /{meeting}/hang-up`: hangs up, which ends a call between two for both.
pub(crate) async fn store_hang_up<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<HungUp>> {
    Ok(Json(hung_up(id, user.member()).await?))
}

pub(crate) async fn hung_up(id: MeetingId, member: Member) -> laravel::Result<HungUp> {
    Ok(HungUp {
        ended: crate::hang_up(id, member).await?,
    })
}

/// `POST /{meeting}/end`: ends the meeting for everyone, as a host.
pub(crate) async fn store_end<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<NoContent> {
    crate::end(id, &*user).await?;
    Ok(NoContent)
}

/// What a recording asks everyone for.
#[laravel::input]
pub(crate) struct RecordsInput {
    /// `sound`, `transcript` or `sound_and_transcript`; `sound` when left out.
    records: Option<String>,
}

/// What `input` asks for; a validation error under `records` for anything else.
pub(crate) fn records_of(input: Option<&str>) -> laravel::Result<Records> {
    match input.unwrap_or("sound") {
        "sound" => Ok(Records::Sound),
        "transcript" => Ok(Records::Transcript),
        "sound_and_transcript" => Ok(Records::SoundAndTranscript),
        _ => Err(invalid("records", RECORDS_INVALID)),
    }
}

/// `POST /{meeting}/recording`: starts recording, as a host, or in a call or a huddle as whoever may
/// record, for the sound, a transcript or both.
pub(crate) async fn store_recording<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<Json<Recording>> {
    crate::recordings::may_record_in(id, &*user).await?;
    let input: RecordsInput = request.parse()?;
    let records = records_of(input.records.as_deref())?;
    Ok(Json(crate::start_recording(id, &*user, records).await?))
}

/// `PUT /{meeting}/recording/permission`: lets a scheduled meeting be recorded, as a host who may record.
pub(crate) async fn update_recording_permission<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<NoContent> {
    crate::allow_recording(id, &*user).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/recording/permission`: lets it be recorded no more, while nothing of it was.
pub(crate) async fn destroy_recording_permission<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<NoContent> {
    crate::disallow_recording(id, &*user).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/recording`: stops recording, as a host, or in a call or a huddle as whoever may record.
pub(crate) async fn destroy_recording<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<NoContent> {
    crate::stop_recording(id, &*user).await?;
    Ok(NoContent)
}

/// How long a guest link lasts.
#[laravel::input]
pub(crate) struct GuestLinkInput {
    /// Hours, from 1 to [`MAX_GUEST_LINK_HOURS`](crate::MAX_GUEST_LINK_HOURS); 24 without.
    pub(crate) valid_for_hours: Option<i64>,
}

/// `POST /{meeting}/guest-link`: a signed link that lets guests ask to join, as a host.
pub(crate) async fn store_guest_link<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
    request: Request,
) -> laravel::Result<Json<GuestLink>> {
    crate::guests::hand_out_guest_link(id, &*user).await?;
    let GuestLinkInput { valid_for_hours } = request.parse()?;
    Ok(Json(guest_link(id, valid_for_hours)?))
}

/// The guests of a meeting.
#[derive(Serialize)]
pub(crate) struct Guests {
    guests: Vec<Guest>,
}

/// `GET /{meeting}/guests`: the meeting's guests, as a host.
pub(crate) async fn guests<U: MeetingUser>(
    user: Authenticated<U>,
    Params(id): Params<MeetingId>,
) -> laravel::Result<Json<Guests>> {
    Ok(Json(Guests {
        guests: crate::guests_of(id, &*user).await?,
    }))
}

/// `PUT /{meeting}/guests/{guest}/admission`: lets a waiting guest in, as a host.
pub(crate) async fn update_admission<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, guest)): Params<(MeetingId, GuestId)>,
) -> laravel::Result<NoContent> {
    crate::admit(id, &*user, guest).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/guests/{guest}/admission`: turns a guest away, as a host.
pub(crate) async fn destroy_admission<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, guest)): Params<(MeetingId, GuestId)>,
) -> laravel::Result<NoContent> {
    crate::turn_away(id, &*user, guest).await?;
    Ok(NoContent)
}

/// `PUT /{meeting}/consents/{kind}`: gives the user's consent to a recording or a transcript.
pub(crate) async fn update_consent<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, kind)): Params<(MeetingId, String)>,
) -> laravel::Result<NoContent> {
    crate::give_consent(id, Attendee::Member(user.member()), consent_kind(&kind)?).await?;
    Ok(NoContent)
}

/// `DELETE /{meeting}/consents/{kind}`: declines for the user, or withdraws their consent.
pub(crate) async fn destroy_consent<U: MeetingUser>(
    user: Authenticated<U>,
    Params((id, kind)): Params<(MeetingId, String)>,
) -> laravel::Result<NoContent> {
    crate::withdraw_consent(id, Attendee::Member(user.member()), consent_kind(&kind)?).await?;
    Ok(NoContent)
}

/// `404` unless `member` takes part in the meeting `id`.
pub(crate) async fn taking_part(id: MeetingId, member: Member) -> laravel::Result<()> {
    participant(id, member).await?.or_abort(404).map(drop)
}

/// `404` unless `account` takes part in the meeting `id`, `403` unless they host it.
pub(crate) async fn hosts(id: MeetingId, account: &impl MeetingAccount) -> laravel::Result<()> {
    let meeting: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    hosting(&meeting, account).await.map(drop)
}

/// What the application gave the package.
pub(crate) async fn application() -> laravel::Result<Inject<Application>> {
    laravel::resolve::<Application>().await
}
