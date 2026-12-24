//! The routes of guests, who have no account: each opens only with a signed address.
//!
//! A host hands out a guest link, signed for the meeting and lasting as long as they chose. A guest who arrives through
//! it gets addresses of their own, signed for them, to ask whether they were let in, to fetch a token and to give or
//! withdraw a consent; nobody else can guess them, and the guest needs no session or cookie.

use laravel::http::{Created, NoContent};
use laravel::lang;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::url::{self, InvalidSignature};
use serde::Serialize;

use crate::guests::name_error;
use crate::http::consent_kind_argument;
use crate::messages::{GUEST_CONSENT_REQUIRED, GUEST_LINK_DURATION, GUEST_LINK_EXPIRED, MEETING_ENDED};
use crate::refused::{invalid, not_now};
use crate::{Attendee, ConsentKind, Guest, GuestId, GuestName, GuestState, Joined, MeetingId};

/// The longest a guest link lasts: a week.
pub const MAX_GUEST_LINK_HOURS: i64 = 168;

/// How long a guest link lasts when the host doesn't say.
const GUEST_LINK_HOURS: i64 = 24;

/// How long the addresses of a guest who arrived last: a long meeting's day.
const GUEST_ADDRESS_HOURS: i64 = 12;

/// A guest link, and when it runs out.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct GuestLink {
    pub(crate) url: String,
    pub(crate) expires_at: Timestamp,
}

/// A signed link to the meeting `id` for guests, lasting `hours`, 24 without.
pub(crate) fn guest_link(id: MeetingId, hours: Option<i64>) -> laravel::Result<GuestLink> {
    let hours = hours.unwrap_or(GUEST_LINK_HOURS);
    if !(1..=MAX_GUEST_LINK_HOURS).contains(&hours) {
        return Err(invalid("valid_for_hours", GUEST_LINK_DURATION));
    }
    let expires_at = laravel::now().timestamp() + hours.hours();
    Ok(GuestLink {
        url: url::temporary_signed_route(show, expires_at, id.get())?,
        expires_at,
    })
}

/// Fails unless `request` came by an address the application signed: `410` once it ran out, `403` for one that was
/// changed or never signed.
fn signed(request: &Request) -> laravel::Result<()> {
    match request.validate_signature(&[]) {
        Ok(()) => Ok(()),
        Err(InvalidSignature::Expired) => Err(laravel::abort_with(410, lang::get!(GUEST_LINK_EXPIRED))),
        Err(_) => Err(laravel::abort(403)),
    }
}

/// Fails unless `request` came by a guest link to the meeting `id` the application signed, as [`signed`]; a link that
/// ran out to a meeting that is over says that it ended with `409`, since asking a host for a new one would be in vain.
async fn signed_link(request: &Request, id: MeetingId) -> laravel::Result<()> {
    match signed(request) {
        Err(error) if error.status() == StatusCode::GONE && crate::guests::is_over_behind_link(id).await? => {
            Err(not_now(MEETING_ENDED))
        }
        signed => signed,
    }
}

/// `GET /guests/{meeting}`: the meeting the guest link leads to, for the page that asks the guest's name.
#[cfg(not(feature = "ui"))]
pub(crate) async fn show(Params(id): Params<MeetingId>, request: Request) -> laravel::Result<Json<crate::Meeting>> {
    signed_link(&request, id).await?;
    Ok(Json(crate::meeting_for_guests(id).await?))
}

/// `GET /guests/{meeting}`: the lobby; as JSON, the meeting the guest link leads to. A link that ran out shows the
/// lobby saying so with `410`, a meeting that ended or missed its time with `409` (whether the link ran out or not),
/// rather than an error page a guest can't place.
#[cfg(feature = "ui")]
pub(crate) async fn show(Params(id): Params<MeetingId>, request: Request) -> laravel::Result<Response> {
    use super::pages::{LobbyClosed, guest};

    if request.wants_json() {
        signed_link(&request, id).await?;
        return Ok(Json(crate::meeting_for_guests(id).await?).into_response());
    }
    match request.validate_signature(&[]) {
        Ok(()) => {}
        Err(InvalidSignature::Expired) => {
            let closed = if crate::guests::is_over_behind_link(id).await? {
                LobbyClosed::Ended
            } else {
                LobbyClosed::Expired
            };
            return guest(None, &request, Some(closed)).await;
        }
        Err(_) => return Err(laravel::abort(403)),
    }
    let meeting = crate::guests::meeting_behind_link(id).await?;
    let closed = meeting.is_over(crate::locking::now()?).then_some(LobbyClosed::Ended);
    guest(Some(meeting.into_meeting()?), &request, closed).await
}

/// What a guest gives when they arrive.
#[laravel::input]
pub(crate) struct ArrivalInput {
    /// Their name, as the hosts and the room will show it.
    #[validate(required)]
    name: String,
    /// That their name, sound and picture may be shared with the meeting.
    #[validate(required)]
    consent: bool,
    /// Whether they consent to be recorded; nobody has to.
    recording: Option<bool>,
    /// Whether they consent to their words being written down; nobody has to.
    transcript: Option<bool>,
}

/// Where a guest stands, and their own addresses.
#[derive(Serialize)]
pub(crate) struct Arrived {
    guest: Guest,
    state_url: String,
    token_url: String,
    consents_url: String,
}

/// `POST /guests/{meeting}`: a guest asks to join, and waits until a host lets them in.
pub(crate) async fn store(Params(id): Params<MeetingId>, request: Request) -> laravel::Result<Created<Arrived>> {
    signed_link(&request, id).await?;
    crate::meeting_for_guests(id).await?;
    let ArrivalInput {
        name,
        consent,
        recording,
        transcript,
    } = request.parse()?;
    let name = GuestName::parse(&name).map_err(name_error)?;
    if !consent {
        return Err(invalid("consent", GUEST_CONSENT_REQUIRED));
    }
    let consents: Vec<ConsentKind> = [
        (recording, ConsentKind::Recording),
        (transcript, ConsentKind::Transcript),
    ]
    .into_iter()
    .filter_map(|(given, kind)| (given == Some(true)).then_some(kind))
    .collect();
    let guest = crate::arrive(id, name, &consents).await?;
    let until = laravel::now().timestamp() + GUEST_ADDRESS_HOURS.hours();
    let own = (id.get(), guest.id.get());
    Ok(Created(Arrived {
        state_url: url::temporary_signed_route(state, until, own)?,
        token_url: url::temporary_signed_route(store_token, until, own)?,
        consents_url: url::temporary_signed_route(update_consent, until, own)?,
        guest,
    }))
}

/// Whether the guest waits, was let in or turned away, or the meeting ended.
#[derive(Serialize)]
pub(crate) struct Standing {
    state: GuestState,
}

/// `GET /guests/{meeting}/{guest}`: where the guest stands.
pub(crate) async fn state(
    Params((id, guest)): Params<(MeetingId, GuestId)>,
    request: Request,
) -> laravel::Result<Json<Standing>> {
    signed(&request)?;
    Ok(Json(Standing {
        state: crate::guest_state(id, guest).await?,
    }))
}

/// `POST /guests/{meeting}/{guest}/token`: the media server's address and a token, once a host let the guest in.
pub(crate) async fn store_token(
    Params((id, guest)): Params<(MeetingId, GuestId)>,
    request: Request,
) -> laravel::Result<Json<Joined>> {
    signed(&request)?;
    Ok(Json(crate::guest_join(id, guest).await?))
}

/// A consent a guest gives, declines or withdraws.
#[laravel::input]
pub(crate) struct ConsentInput {
    /// `recording` or `transcript`.
    #[validate(required)]
    kind: String,
    /// Whether they give it, or decline or withdraw it.
    #[validate(required)]
    given: bool,
}

/// `PUT /guests/{meeting}/{guest}/consents`: the guest gives, declines or withdraws a consent.
pub(crate) async fn update_consent(
    Params((id, guest)): Params<(MeetingId, GuestId)>,
    request: Request,
) -> laravel::Result<NoContent> {
    signed(&request)?;
    let ConsentInput { kind, given } = request.parse()?;
    let kind = consent_kind_argument(&kind)?;
    let attendee = Attendee::Guest(guest);
    if given {
        crate::give_consent(id, attendee, kind).await?;
    } else {
        crate::withdraw_consent(id, attendee, kind).await?;
    }
    Ok(NoContent)
}
