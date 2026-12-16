//! Reading meetings: the list of a member's meetings, and one meeting with who is in it.

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel_rust_chat::Member;
use serde::Serialize;

use crate::attending::participant;
use crate::consents::consents_in;
use crate::guests::guests_in;
use crate::rows::{MeetingRow, ParticipantRow, columns_of};
use crate::{Consent, Guest, Meeting, MeetingAbility, MeetingAccount, MeetingId, Participant, Role};

/// How many meetings a page of a list holds.
pub const PER_PAGE: u64 = 50;

/// Which of a member's meetings a list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Shelf {
    /// Those that run now or haven't started: huddles and calls that haven't ended, and scheduled meetings to come.
    #[default]
    Open,
    /// Those that have ended.
    Past,
}

/// A meeting as one of its participants sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Present {
    /// The meeting.
    pub meeting: Meeting,
    /// The viewer's role in it.
    pub role: Role,
    /// Its participants, in the order they were invited.
    pub participants: Vec<Participant>,
    /// Its guests, for a host; none for everyone else.
    pub guests: Option<Vec<Guest>>,
    /// The consents given and not withdrawn.
    pub consents: Vec<Consent>,
}

/// A page of `member`'s meetings on `shelf`, the newest first, before the meeting `before` if given: one query.
///
/// # Errors
///
/// The database's error.
pub async fn meetings_of(member: Member, shelf: Shelf, before: Option<MeetingId>) -> laravel::Result<Vec<Meeting>> {
    let (kind, id) = columns_of(member)?;
    let mut query = db::table("meetings")
        .select(["meetings.*"])
        .join(
            "meeting_participants",
            col("meeting_participants.meeting_id").eq(col("meetings.id")),
        )
        .filter(col("meeting_participants.member_kind").eq(kind))
        .filter(col("meeting_participants.member_id").eq(id));
    query = match shelf {
        Shelf::Open => query.filter(col("meetings.ended_at").is_null()),
        Shelf::Past => query.filter(col("meetings.ended_at").is_not_null()),
    };
    if let Some(before) = before {
        query = query.filter(col("meetings.id").lt(before));
    }
    let rows: Vec<MeetingRow> = query.order_by(col("meetings.id").desc()).limit(PER_PAGE).get().await?;
    rows.into_iter().map(MeetingRow::into_meeting).collect()
}

/// The meeting `id` as `viewer`, who takes part in it, sees it: four queries, a fifth for a host's guests.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `viewer` doesn't take part in it.
/// - The database's error.
pub async fn meeting(id: MeetingId, viewer: &impl MeetingAccount) -> laravel::Result<Present> {
    let row: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    let own = participant(id, viewer.member()).await?.or_abort(404)?;
    let rows: Vec<ParticipantRow> = db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .order_by(col("id").asc())
        .get()
        .await?;
    let hosts = own.role == Role::Host || viewer.may(MeetingAbility::Moderate).await?;
    let guests = if hosts { Some(guests_in(&row).await?) } else { None };
    Ok(Present {
        role: own.role,
        participants: rows.into_iter().map(ParticipantRow::into_participant).collect(),
        guests,
        consents: consents_in(id).await?,
        meeting: row.into_meeting()?,
    })
}
