//! Consents to a recording or a transcript: each attendee gives their own, and may withdraw it.
//!
//! A recording or a transcript of a meeting needs the consent of everyone in it (§ 201 StGB, Art. 6 and 7 GDPR). The
//! package keeps who consented to what and when, and when they withdrew; what is recorded with them comes later.

use laravel::Enum;
use laravel::db::{self, FromRow, col, values};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::attending::{members_of, participant};
use crate::events::ConsentChanged;
use crate::locking::{ATTEMPTS, locked, now, still_running};
use crate::rows::{MeetingRow, MemberKind, columns_of, member_from};
use crate::{Attendee, GuestId, MeetingId};

/// What an attendee consents to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingConsentKind"))]
pub enum ConsentKind {
    /// That the meeting is recorded, their sound and picture among it.
    Recording,
    /// That what they say is written down.
    Transcript,
}

/// A consent given and not withdrawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingConsent"))]
pub struct Consent {
    /// Who gave it.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub attendee: Attendee,
    /// To what.
    pub kind: ConsentKind,
    /// When.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub given_at: Timestamp,
}

/// How an attendee is kept in the columns `attendee_kind` and `attendee_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
enum AttendeeKind {
    Person,
    Agent,
    Guest,
}

fn columns(attendee: Attendee) -> laravel::Result<(AttendeeKind, i64)> {
    match attendee {
        Attendee::Member(member) => {
            let (kind, id) = columns_of(member)?;
            let kind = match kind {
                MemberKind::Person => AttendeeKind::Person,
                MemberKind::Agent => AttendeeKind::Agent,
            };
            Ok((kind, id))
        }
        Attendee::Guest(guest) => Ok((AttendeeKind::Guest, guest.get())),
    }
}

#[derive(FromRow)]
struct ConsentRow {
    attendee_kind: AttendeeKind,
    attendee_id: i64,
    kind: ConsentKind,
    given_at: Timestamp,
}

impl ConsentRow {
    const fn into_consent(self) -> Consent {
        let attendee = match self.attendee_kind {
            AttendeeKind::Person => Attendee::Member(member_from(MemberKind::Person, self.attendee_id)),
            AttendeeKind::Agent => Attendee::Member(member_from(MemberKind::Agent, self.attendee_id)),
            AttendeeKind::Guest => Attendee::Guest(GuestId::new(self.attendee_id)),
        };
        Consent {
            attendee,
            kind: self.kind,
            given_at: self.given_at,
        }
    }
}

/// `attendee` consents to `kind` in the meeting `id`, which they take part in or a host let them into as a guest.
/// Consenting again changes nothing.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `attendee` isn't in it.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended.
/// - The database's error.
pub async fn give_consent(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        attending(&meeting, attendee).await?;
        still_running(&meeting)?;
        let (attendee_kind, attendee_id) = columns(attendee)?;
        let row = consent_of(id, attendee, kind)?;
        let now = now()?;
        if let Some(kept) = row.clone().first::<ConsentRowState>().await? {
            if kept.withdrawn_at.is_none() {
                return Ok(());
            }
            row.update(values! { given_at: now, withdrawn_at: None::<Timestamp> })
                .await?;
        } else {
            db::table("meeting_consents")
                .insert(values! {
                    meeting_id: id,
                    attendee_kind: attendee_kind,
                    attendee_id: attendee_id,
                    kind: kind,
                    given_at: now,
                })
                .await?;
        }
        changed(&meeting, attendee, kind, true).await
    })
    .await
}

/// `attendee` withdraws their consent to `kind` in the meeting `id`; a consent not given stays as it is. It may be
/// withdrawn after the meeting, too.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `attendee` isn't in it.
/// - The database's error.
pub async fn withdraw_consent(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        attending(&meeting, attendee).await?;
        let withdrawn = consent_of(id, attendee, kind)?
            .filter(col("withdrawn_at").is_null())
            .update(values! { withdrawn_at: now()? })
            .await?;
        if withdrawn == 0 {
            return Ok(());
        }
        changed(&meeting, attendee, kind, false).await
    })
    .await
}

/// The consents given in the meeting `id` and not withdrawn, in the order they were given.
pub(crate) async fn consents_in(id: MeetingId) -> laravel::Result<Vec<Consent>> {
    let rows: Vec<ConsentRow> = db::table("meeting_consents")
        .filter(col("meeting_id").eq(id))
        .filter(col("withdrawn_at").is_null())
        .order_by(col("given_at").asc())
        .order_by(col("id").asc())
        .get()
        .await?;
    Ok(rows.into_iter().map(ConsentRow::into_consent).collect())
}

#[derive(FromRow)]
struct ConsentRowState {
    withdrawn_at: Option<Timestamp>,
}

/// The row of `attendee`'s consent to `kind` in the meeting `id`.
fn consent_of(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<db::Builder> {
    let (attendee_kind, attendee_id) = columns(attendee)?;
    Ok(db::table("meeting_consents")
        .filter(col("meeting_id").eq(id))
        .filter(col("attendee_kind").eq(attendee_kind))
        .filter(col("attendee_id").eq(attendee_id))
        .filter(col("kind").eq(kind)))
}

/// `404` unless `attendee` takes part in `meeting`, or is a guest a host let in.
async fn attending(meeting: &MeetingRow, attendee: Attendee) -> laravel::Result<()> {
    let is_there = match attendee {
        Attendee::Member(member) => participant(meeting.id, member).await?.is_some(),
        Attendee::Guest(guest) => {
            db::table("meeting_guests")
                .filter(col("id").eq(guest))
                .filter(col("meeting_id").eq(meeting.id))
                .filter(col("admitted_at").is_not_null())
                .filter(col("turned_away_at").is_null())
                .exists()
                .await?
        }
    };
    laravel::abort_unless(is_there, 404)
}

async fn changed(meeting: &MeetingRow, attendee: Attendee, kind: ConsentKind, given: bool) -> laravel::Result<()> {
    ConsentChanged {
        meeting_id: meeting.id,
        attendee,
        kind,
        given,
        recipients: members_of(meeting.id).await?,
    }
    .dispatch()
    .await
}
