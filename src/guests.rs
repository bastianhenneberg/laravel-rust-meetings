//! Guests without an account: they come by a signed link, wait in the lobby, and join once a host lets them in.
//!
//! The lobby is the package's, not the media server's: a guest gets a token for the room only after a host let them
//! in, so that someone waiting sees nobody in the room, not even who is there.

use std::fmt;

use laravel::db::{self, col, values};
use laravel::prelude::*;

use crate::attending::{Joined, hosting, hosts_of};
use crate::consents::give_on_arrival;
use crate::events::{GuestAnswered, GuestWaiting};
use crate::jobs::TellMediaServer;
use crate::locking::{ATTEMPTS, locked, now, still_running, touched};
use crate::media::{Grants, Media};
use crate::messages::{
    GUEST_NAME_INVALID, GUEST_TURNED_AWAY, GUEST_WAITING, GUESTS_NOT_ALLOWED, RECORDING_NOT_ALLOWED,
};
use crate::recordings;
use crate::refused::{invalid, not_now, refused};
use crate::rows::{GuestRow, MeetingRow};
use crate::{Attendee, ConsentKind, Guest, GuestId, GuestState, Meeting, MeetingAccount, MeetingId};

/// The longest a guest's name may be.
pub const MAX_GUEST_NAME_CHARS: usize = 80;

/// A guest's name, as they give it: shown to the hosts and in the room, so it shows something, fits on a line, and
/// has no control character and nothing that turns the text around.
///
/// ```
/// use laravel_rust_meetings::GuestName;
///
/// assert_eq!(GuestName::parse("  Ada Lovelace ")?.as_str(), "Ada Lovelace");
/// assert!(GuestName::parse("Ada\u{202E}").is_err());
/// # Ok::<(), laravel_rust_meetings::GuestNameInvalid>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestName(String);

impl GuestName {
    /// The name `text`, without the whitespace around it.
    ///
    /// # Errors
    ///
    /// [`GuestNameInvalid`] for a name that shows nothing, is longer than [`MAX_GUEST_NAME_CHARS`], or has a control
    /// character or a bidi embedding, override or isolate.
    pub fn parse(text: &str) -> Result<Self, GuestNameInvalid> {
        let name = text.trim();
        let turns_around = |c: char| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if name.is_empty()
            || name.chars().count() > MAX_GUEST_NAME_CHARS
            || name.chars().any(|c| c.is_control() || turns_around(c))
        {
            return Err(GuestNameInvalid);
        }
        Ok(Self(name.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Text that is no [`GuestName`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GuestNameInvalid;

impl fmt::Display for GuestNameInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(GUEST_NAME_INVALID)
    }
}

impl std::error::Error for GuestNameInvalid {}

/// The meeting `id` as a guest link shows it, before the guest gives their name.
///
/// # Errors
///
/// - `404` when the meeting isn't there or doesn't let guests in.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended.
/// - The database's error.
pub async fn meeting_for_guests(id: MeetingId) -> laravel::Result<Meeting> {
    let meeting = meeting_behind_link(id).await?;
    still_running(&meeting)?;
    meeting.into_meeting()
}

/// The meeting `id` a guest link leads to, ended or not; `404` when it isn't there or doesn't let guests in.
pub(crate) async fn meeting_behind_link(id: MeetingId) -> laravel::Result<MeetingRow> {
    let meeting: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    laravel::abort_unless(meeting.allows_guests, 404)?;
    Ok(meeting)
}

/// Whether the meeting `id` a guest link leads to is over, so that a host couldn't hand out a new link to it either;
/// not when it isn't there or doesn't let guests in.
pub(crate) async fn is_over_behind_link(id: MeetingId) -> laravel::Result<bool> {
    let meeting: Option<MeetingRow> = db::table("meetings")
        .filter(col("id").eq(id) & col("allows_guests").eq(true))
        .first()
        .await?;
    let now = now()?;
    Ok(meeting.is_some_and(|meeting| meeting.is_over(now)))
}

/// Lets `by` hand out a guest link for the meeting `id` now, which counts as something happening to it: they host it,
/// and it lets guests in.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it or it doesn't let guests in.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended.
/// - The database's error.
pub async fn hand_out_guest_link(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        still_running(&meeting)?;
        if !meeting.allows_guests {
            return Err(refused(GUESTS_NOT_ALLOWED));
        }
        touched(id).await
    })
    .await
}

/// A guest called `name` asks to join the meeting `id`, having agreed to be seen and heard in it: they wait until a
/// host lets them in, and the hosts hear of them.
///
/// `consents` is what they consent to already; nobody has to, and whoever doesn't
/// is asked once the meeting is recorded.
///
/// # Errors
///
/// - `404` when the meeting isn't there or doesn't let guests in.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended.
/// - `422` under `recording` or `transcript` for a consent to a meeting scheduled without recording: nothing is kept.
/// - The database's error.
pub async fn arrive(id: MeetingId, name: GuestName, consents: &[ConsentKind]) -> laravel::Result<Guest> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        laravel::abort_unless(meeting.allows_guests, 404)?;
        still_running(&meeting)?;
        if !meeting.allows_recording
            && let Some(kind) = consents.first()
        {
            return Err(invalid(consent_field(*kind), RECORDING_NOT_ALLOWED));
        }
        let now = now()?;
        let guest_id = GuestId::new(
            db::table("meeting_guests")
                .insert_get_id(
                    values! {
                        meeting_id: id,
                        name: name.as_str(),
                        consent_at: now,
                        arrived_at: now,
                    },
                    "id",
                )
                .await?,
        );
        give_on_arrival(&meeting, guest_id, consents).await?;
        touched(id).await?;
        let guest = guest_row(id, guest_id).await?.into_guest(&meeting, now);
        GuestWaiting {
            meeting_id: id,
            guest: guest.clone(),
            recipients: hosts_of(id).await?,
        }
        .dispatch()
        .await?;
        Ok(guest)
    })
    .await
}

/// The field of the arrival that asks for a consent of `kind`.
const fn consent_field(kind: ConsentKind) -> &'static str {
    match kind {
        ConsentKind::Recording => "recording",
        ConsentKind::Transcript => "transcript",
    }
}

/// Lets the waiting guest `guest` into the meeting `id`, as `by`, who hosts it. Letting them in again changes nothing.
///
/// # Errors
///
/// - `404` when the meeting or the guest isn't there, or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it, [`NotNow`](crate::NotNow) (`409`) once it has
///   ended or when a host turned the guest away.
/// - The database's error.
pub async fn admit(id: MeetingId, by: &impl MeetingAccount, guest: GuestId) -> laravel::Result<()> {
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        still_running(&meeting)?;
        let row = guest_row(id, guest).await?;
        match row.state(&meeting, now()?) {
            GuestState::Admitted => return Ok(()),
            GuestState::TurnedAway => return Err(not_now(GUEST_TURNED_AWAY)),
            _ => {}
        }
        db::table("meeting_guests")
            .filter(col("id").eq(guest))
            .update(values! { admitted_at: now()? })
            .await?;
        touched(id).await?;
        answered(id, guest, true, by_member).await
    })
    .await
}

/// Turns the guest `guest` of the meeting `id` away, as `by`, who hosts it; a guest let in before is taken out of the
/// room. Turning them away again changes nothing.
///
/// # Errors
///
/// - `404` when the meeting or the guest isn't there, or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it.
/// - The database's error.
pub async fn turn_away(id: MeetingId, by: &impl MeetingAccount, guest: GuestId) -> laravel::Result<()> {
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        let row = guest_row(id, guest).await?;
        if row.turned_away_at.is_some() {
            return Ok(());
        }
        db::table("meeting_guests")
            .filter(col("id").eq(guest))
            .update(values! { turned_away_at: now()? })
            .await?;
        touched(id).await?;
        answered(id, guest, false, by_member).await?;
        if row.admitted_at.is_some() {
            TellMediaServer::remove(meeting.room(), Attendee::Guest(guest))
                .dispatch()
                .await?;
            recordings::sync_if_running(id).await?;
        }
        Ok(())
    })
    .await
}

/// A token for the guest `guest` to join the meeting `id`, once a host let them in.
///
/// # Errors
///
/// - `404` when the meeting or the guest isn't there.
/// - [`NotNow`](crate::NotNow) (`409`) while they wait or once the meeting has ended, [`Refused`](crate::Refused)
///   (`403`) when a host turned them away.
/// - The media server's or the database's error.
pub async fn guest_join(id: MeetingId, guest: GuestId) -> laravel::Result<Joined> {
    let (meeting, row) = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        let row = guest_row(id, guest).await?;
        Ok((meeting, row))
    })
    .await?;
    match row.state(&meeting, now()?) {
        GuestState::Admitted => {}
        GuestState::Waiting => return Err(not_now(GUEST_WAITING)),
        GuestState::TurnedAway => return Err(refused(GUEST_TURNED_AWAY)),
        GuestState::Ended => still_running(&meeting)?,
    }
    let attendee = Attendee::Guest(guest);
    let token = laravel::resolve::<Media>()
        .await?
        .join_token(&meeting.room(), attendee, row.name(), &Grants::for_guest())
        .await?;
    Ok(Joined {
        meeting_id: id,
        attendee,
        token,
    })
}

/// Where the guest `guest` of the meeting `id` stands, for the page they wait on.
///
/// # Errors
///
/// - `404` when the meeting or the guest isn't there.
/// - The database's error.
pub async fn guest_state(id: MeetingId, guest: GuestId) -> laravel::Result<GuestState> {
    let meeting: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    Ok(guest_row(id, guest).await?.state(&meeting, now()?))
}

/// The guests of the meeting `id`, as `by`, who hosts it, sees them: in the order they came.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it.
/// - The database's error.
pub async fn guests_of(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<Vec<Guest>> {
    let meeting: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    hosting(&meeting, by).await?;
    guests_in(&meeting).await
}

/// The guests of `meeting`, in the order they came.
pub(crate) async fn guests_in(meeting: &MeetingRow) -> laravel::Result<Vec<Guest>> {
    let rows: Vec<GuestRow> = db::table("meeting_guests")
        .filter(col("meeting_id").eq(meeting.id))
        .order_by(col("id").asc())
        .get()
        .await?;
    let now = now()?;
    Ok(rows.into_iter().map(|row| row.into_guest(meeting, now)).collect())
}

/// The guest `guest` of the meeting `id`; `404` when they aren't one of its guests.
async fn guest_row(id: MeetingId, guest: GuestId) -> laravel::Result<GuestRow> {
    db::table("meeting_guests")
        .filter(col("id").eq(guest))
        .filter(col("meeting_id").eq(id))
        .first()
        .await?
        .or_abort(404)
}

/// Tells the hosts that `by` let `guest` in or turned them away.
async fn answered(id: MeetingId, guest: GuestId, admitted: bool, by: laravel_rust_chat::Member) -> laravel::Result<()> {
    GuestAnswered {
        meeting_id: id,
        guest_id: guest,
        admitted,
        by,
        recipients: hosts_of(id).await?,
    }
    .dispatch()
    .await
}

/// The validation error (`422`) of a guest's name.
pub(crate) fn name_error(error: GuestNameInvalid) -> laravel::Error {
    invalid("name", &error.to_string())
}
