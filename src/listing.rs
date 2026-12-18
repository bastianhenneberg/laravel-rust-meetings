//! Reading meetings: the list of a member's meetings, and one meeting with who is in it.

use laravel::Enum;
use laravel::db::{self, Condition, col};
use laravel::prelude::*;
use laravel_rust_chat::Member;
use serde::{Deserialize, Serialize};

use crate::attending::participant;
use crate::consents::{answer_of, answers_in, given};
use crate::creating::RING_SECONDS;
use crate::guests::guests_in;
use crate::locking::now;
use crate::recordings::latest_in;
use crate::rows::{MeetingRow, ParticipantRow, is_member};
use crate::{
    Attendee, CallState, Consent, ConsentAnswer, ConsentKind, Guest, Meeting, MeetingAbility, MeetingAccount,
    MeetingId, MeetingKind, Participant, Recording, Role,
};

/// How many meetings a page of a list holds.
pub const PER_PAGE: u64 = 50;

/// Which of a member's meetings a list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingShelf"))]
pub enum Shelf {
    /// Those that run now or haven't started: huddles and calls that haven't ended, and scheduled meetings to come.
    /// A scheduled meeting that never started is open until its planned end, or a day after its planned start.
    #[default]
    Open,
    /// Those that have ended, and scheduled meetings that never started in their time.
    Past,
    /// Those that run now: the member's meetings that started and haven't ended, and the huddles that run in the
    /// conversations they are a member of, which they may join.
    Running,
}

/// How long after its planned start a scheduled meeting without a planned end, which never started, stays open.
pub(crate) const UNSTARTED_OPEN_HOURS: i64 = 24;

/// A meeting as one of its participants sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingPresent"))]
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
    /// What the viewer answered when asked whether they may be recorded; nothing while they haven't.
    pub recording_answer: Option<ConsentAnswer>,
    /// What the viewer answered when asked whether their words may be written down; nothing while they haven't.
    pub transcript_answer: Option<ConsentAnswer>,
    /// The meeting's latest recording, running or over, when it allows recording.
    pub recording: Option<Recording>,
}

/// A page of `member`'s meetings on `shelf`, the newest first, before the meeting `before` if given: one query.
///
/// # Errors
///
/// The database's error.
pub async fn meetings_of(member: Member, shelf: Shelf, before: Option<MeetingId>) -> laravel::Result<Vec<Meeting>> {
    let taking_part = db::table("meeting_participants")
        .select(["meeting_id"])
        .filter(is_member(member, "member")?);
    let mut query = db::table("meetings").filter(match shelf {
        Shelf::Open => col("id").is_in(taking_part) & col("ended_at").is_null() & !missed_its_time()?,
        Shelf::Past => col("id").is_in(taking_part) & (col("ended_at").is_not_null() | missed_its_time()?),
        Shelf::Running => {
            let conversations = db::table("chat_members")
                .select(["conversation_id"])
                .filter(is_member(member, "member")?)
                .filter(col("left_at").is_null());
            col("ended_at").is_null()
                & ((col("id").is_in(taking_part) & col("started_at").is_not_null())
                    | (col("running_key").is_not_null() & col("conversation_id").is_in(conversations)))
        }
    });
    if let Some(before) = before {
        query = query.filter(col("id").lt(before));
    }
    let rows: Vec<MeetingRow> = query.order_by(col("id").desc()).limit(PER_PAGE).get().await?;
    rows.into_iter().map(MeetingRow::into_meeting).collect()
}

/// The call that rings for `member` now, for a page that opens while it rings.
///
/// The newest if two do: one they haven't answered, that hasn't ended and is younger than [`RING_SECONDS`], should
/// the job that marks it missed be late.
///
/// # Errors
///
/// The database's error.
pub async fn ringing_for(member: Member) -> laravel::Result<Option<Meeting>> {
    let rings = db::table("meeting_participants")
        .select(["meeting_id"])
        .filter(is_member(member, "member")?)
        .filter(col("call_state").eq(CallState::Ringing));
    let row: Option<MeetingRow> = db::table("meetings")
        .filter(
            col("id").is_in(rings) & col("ended_at").is_null() & col("created_at").gt(now()? - RING_SECONDS.seconds()),
        )
        .order_by(col("id").desc())
        .first()
        .await?;
    row.map(MeetingRow::into_meeting).transpose()
}

/// A scheduled meeting that never started and whose time is over. Each part is true or false, never unknown, so the
/// condition can be negated: a meeting without a planned time never misses it.
fn missed_its_time() -> laravel::Result<Condition> {
    let now = now()?;
    Ok(col("kind").eq(MeetingKind::Scheduled)
        & col("started_at").is_null()
        & ((col("ends_at").is_not_null() & col("ends_at").lt(now))
            | (col("ends_at").is_null()
                & col("starts_at").is_not_null()
                & col("starts_at").lt(now - UNSTARTED_OPEN_HOURS.hours()))))
}

/// The meeting `id` as `viewer`, who takes part in it, sees it: four queries, one more for a
/// host's guests, and one for the recording of a meeting that allows it.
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
    let recording = if row.allows_recording {
        latest_in(id).await?
    } else {
        None
    };
    let answers = answers_in(id).await?;
    Ok(Present {
        role: own.role,
        participants: rows.into_iter().map(ParticipantRow::into_participant).collect(),
        guests,
        recording_answer: answer_of(&answers, Attendee::Member(viewer.member()), ConsentKind::Recording),
        transcript_answer: answer_of(&answers, Attendee::Member(viewer.member()), ConsentKind::Transcript),
        consents: given(&answers),
        recording,
        meeting: row.into_meeting()?,
    })
}
