//! Consents to a recording or a transcript: each attendee gives their own, and may withdraw it.
//!
//! Whoever is recorded or whose words are written down consents first (§ 201 StGB, Art. 6 and 7 GDPR), and who doesn't
//! takes part all the same. The package keeps who consented to what and when, who declined, and who withdrew. A
//! track is recorded only with a [`Consented`], which only a consent kept here makes.

use laravel::Enum;
use laravel::db::{self, FromRow, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::{Deserialize, Serialize};

use crate::attending::{hosting, members_of, participant};
use crate::events::ConsentChanged;
use crate::locking::{ATTEMPTS, locked, now, still_running};
use crate::messages::RECORDING_NOT_ALLOWED;
use crate::recordings::{self, Records, SyncRecording};
use crate::refused::refused;
use crate::restoring::Erased;
use crate::rows::{MeetingRow, MemberKind, columns_of, member_from};
use crate::storing::StoreRecordings;
use crate::transcripts;
use crate::{Attendee, GuestId, MeetingAbility, MeetingAccount, MeetingId};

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

/// What an attendee answered when asked for their consent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingConsentAnswer"))]
pub enum ConsentAnswer {
    /// They consented.
    Given,
    /// They declined.
    Declined,
    /// They consented, and withdrew it.
    Withdrawn,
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
pub(crate) struct ConsentRow {
    pub(crate) id: i64,
    attendee_kind: AttendeeKind,
    attendee_id: i64,
    kind: ConsentKind,
    given_at: Option<Timestamp>,
    withdrawn_at: Option<Timestamp>,
}

impl ConsentRow {
    pub(crate) const fn attendee(&self) -> Attendee {
        match self.attendee_kind {
            AttendeeKind::Person => Attendee::Member(member_from(MemberKind::Person, self.attendee_id)),
            AttendeeKind::Agent => Attendee::Member(member_from(MemberKind::Agent, self.attendee_id)),
            AttendeeKind::Guest => Attendee::Guest(GuestId::new(self.attendee_id)),
        }
    }

    const fn answer(&self) -> ConsentAnswer {
        match (self.given_at, self.withdrawn_at) {
            (Some(_), None) => ConsentAnswer::Given,
            (Some(_), Some(_)) => ConsentAnswer::Withdrawn,
            (None, _) => ConsentAnswer::Declined,
        }
    }
}

/// The proof that an attendee consented to be recorded, which recording their track takes: to keep their sound, to
/// write down what they say, or both, as far as the host asked for it.
///
/// Only the package makes one, from consents it read as given and not withdrawn: a track nobody consented to doesn't
/// compile.
#[derive(Debug)]
pub struct Consented {
    consent_id: i64,
    attendee: Attendee,
    keeps_sound: bool,
    transcript_consent_id: Option<i64>,
}

impl Consented {
    /// Who consented.
    #[must_use]
    pub const fn attendee(&self) -> Attendee {
        self.attendee
    }

    /// Whether their sound is kept, to be listened to: they consented to the recording. Without, their track is
    /// recorded for the transcript alone and deleted once it is written down.
    #[must_use]
    pub const fn keeps_sound(&self) -> bool {
        self.keeps_sound
    }

    /// Whether what they say is written down: they consented to a transcript.
    #[must_use]
    pub const fn is_transcribed(&self) -> bool {
        self.transcript_consent_id.is_some()
    }

    /// The consent their track starts with: the one to the recording, or else the one to the transcript.
    pub(crate) const fn consent_id(&self) -> i64 {
        self.consent_id
    }

    pub(crate) const fn transcript_consent_id(&self) -> Option<i64> {
        self.transcript_consent_id
    }
}

/// `attendee` consents to `kind` in the meeting `id`, which they take part in or a host let them into as a guest.
///
/// Consenting again changes nothing. While the meeting is recorded, their track is recorded from now on.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `attendee` isn't in it.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended.
/// - [`Refused`](crate::Refused) (`403`) when the meeting was scheduled without recording: nothing is kept. Saying no
///   is never refused.
/// - The database's error.
pub async fn give_consent(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        laravel::abort_unless(is_attending(id, attendee).await?, 404)?;
        still_running(&meeting)?;
        if !meeting.allows_recording {
            return Err(refused(RECORDING_NOT_ALLOWED));
        }
        let Some(consent_id) = keep_given(id, attendee, kind).await? else {
            return Ok(());
        };
        changed(&meeting, consent_id, attendee, kind, ConsentAnswer::Given, None).await?;
        recordings::sync_if_running(id).await
    })
    .await
}

/// Keeps that `attendee` consents to `kind` from now on, and answers the consent's key; nothing when they did already.
async fn keep_given(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<Option<i64>> {
    let now = now()?;
    let row = consent_of(id, attendee, kind)?;
    match row.clone().first::<ConsentRow>().await? {
        Some(kept) if kept.answer() == ConsentAnswer::Given => Ok(None),
        Some(kept) => {
            row.update(values! { given_at: now, declined_at: None::<Timestamp>, withdrawn_at: None::<Timestamp> })
                .await?;
            Ok(Some(kept.id))
        }
        None => {
            let (attendee_kind, attendee_id) = columns(attendee)?;
            db::table("meeting_consents")
                .insert_get_id(
                    values! {
                        meeting_id: id,
                        attendee_kind: attendee_kind,
                        attendee_id: attendee_id,
                        kind: kind,
                        given_at: now,
                    },
                    "id",
                )
                .await
                .map(Some)
        }
    }
}

/// Keeps the consents a guest of `meeting` gave when they asked to join, before a host lets them in.
pub(crate) async fn give_on_arrival(
    meeting: &MeetingRow,
    guest: GuestId,
    kinds: &[ConsentKind],
) -> laravel::Result<()> {
    let attendee = Attendee::Guest(guest);
    for kind in kinds {
        if let Some(consent_id) = keep_given(meeting.id, attendee, *kind).await? {
            changed(meeting, consent_id, attendee, *kind, ConsentAnswer::Given, None).await?;
        }
    }
    Ok(())
}

/// `attendee` says no to `kind` in the meeting `id`: a consent they gave is withdrawn, after the meeting too, and one
/// they were never asked for or haven't answered is declined. Saying no again changes nothing.
///
/// Withdrawing the consent to a recording stops their track, and marks everything recorded of them in this meeting
/// as withdrawn. Withdrawing the one to a transcript deletes every line of theirs in the meeting's transcripts, and
/// the sound recorded for them only to be written down.
///
/// # Errors
///
/// - `404` when the meeting isn't there, or `attendee` isn't in it and never answered.
/// - The database's error.
pub async fn withdraw_consent(id: MeetingId, attendee: Attendee, kind: ConsentKind) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        may_withdraw(id, attendee).await?;
        match consent_of(id, attendee, kind)?.first::<ConsentRow>().await? {
            Some(kept) if kept.answer() == ConsentAnswer::Given => withdraw(&meeting, &kept, None).await,
            None if meeting.ended_at.is_none() => {
                let (attendee_kind, attendee_id) = columns(attendee)?;
                let consent_id = db::table("meeting_consents")
                    .insert_get_id(
                        values! {
                            meeting_id: id,
                            attendee_kind: attendee_kind,
                            attendee_id: attendee_id,
                            kind: kind,
                            declined_at: now()?,
                        },
                        "id",
                    )
                    .await?;
                changed(&meeting, consent_id, attendee, kind, ConsentAnswer::Declined, None).await
            }
            _ => Ok(()),
        }
    })
    .await
}

/// A host of the meeting `id`, or `by` who [manages recordings](crate::MeetingAbility::ManageRecordings), withdraws
/// `attendee`'s consent to `kind` on their request, as if they had withdrawn it themselves.
///
/// Such as for a guest after the meeting or someone who can't sign in any more; the log keeps who did it. One that
/// isn't given changes nothing.
///
/// # Errors
///
/// - `404` when the meeting isn't there, `by` neither takes part in it nor manages recordings, or `attendee` never
///   answered in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it and doesn't manage recordings.
/// - The database's error.
pub async fn withdraw_consent_for(
    id: MeetingId,
    attendee: Attendee,
    kind: ConsentKind,
    by: &impl MeetingAccount,
) -> laravel::Result<()> {
    let by_member = by.member();
    let manages = by.may(MeetingAbility::ManageRecordings).await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        if !manages {
            hosting(&meeting, by).await?;
        }
        let kept = consent_of(id, attendee, kind)?
            .first::<ConsentRow>()
            .await?
            .or_abort(404)?;
        if kept.answer() == ConsentAnswer::Given {
            withdraw(&meeting, &kept, Some(by_member)).await?;
        }
        Ok(())
    })
    .await
}

/// Withdraws again the consent of `attendee` to `kind` in `meeting`, whose row the caller locked, which the log says
/// was withdrawn at `logged_at`: unless it is withdrawn or declined already, or was given after that.
pub(crate) async fn withdraw_again(
    meeting: &MeetingRow,
    attendee: Attendee,
    kind: ConsentKind,
    logged_at: Timestamp,
) -> laravel::Result<Erased> {
    let Some(kept) = consent_of(meeting.id, attendee, kind)?.first::<ConsentRow>().await? else {
        return Ok(Erased::Already);
    };
    if kept.answer() != ConsentAnswer::Given {
        return Ok(Erased::Already);
    }
    if kept.given_at.is_some_and(|given| given > logged_at) {
        return Ok(Erased::Newer);
    }
    withdraw(meeting, &kept, None).await?;
    Ok(Erased::Again)
}

/// Withdraws the given consent `kept` in `meeting`, whose row the caller locked; `by` is who did it for the attendee.
async fn withdraw(meeting: &MeetingRow, kept: &ConsentRow, by: Option<Member>) -> laravel::Result<()> {
    let now = now()?;
    db::table("meeting_consents")
        .filter(col("id").eq(kept.id))
        .update(values! { withdrawn_at: now })
        .await?;
    changed(
        meeting,
        kept.id,
        kept.attendee(),
        kept.kind,
        ConsentAnswer::Withdrawn,
        by,
    )
    .await?;
    match kept.kind {
        ConsentKind::Recording => recordings::withdraw_sound(kept.id, now).await?,
        ConsentKind::Transcript => {
            recordings::withdraw_transcript(meeting.id, kept.id, now).await?;
            transcripts::forget_lines_of(meeting.id, kept.attendee(), by).await?;
        }
    }
    SyncRecording::of(meeting.id).dispatch().await?;
    StoreRecordings::of(meeting.id).dispatch().await?;
    Ok(())
}

/// Withdraws every consent `member` gave in `meeting`, whose row the caller locked.
pub(crate) async fn withdraw_all(meeting: &MeetingRow, member: Member) -> laravel::Result<()> {
    let given: Vec<ConsentRow> = given_by(member)?
        .filter(col("meeting_id").eq(meeting.id))
        .order_by(col("id").asc())
        .get()
        .await?;
    for kept in &given {
        withdraw(meeting, kept, None).await?;
    }
    Ok(())
}

/// The meetings `member` gave a consent in that they haven't withdrawn.
pub(crate) async fn meetings_consented_in(member: Member) -> laravel::Result<Vec<MeetingId>> {
    given_by(member)?.pluck("meeting_id").await
}

/// The rows of the consents `member` gave and hasn't withdrawn, in all meetings.
fn given_by(member: Member) -> laravel::Result<db::Builder> {
    let (kind, id) = columns(Attendee::Member(member))?;
    Ok(db::table("meeting_consents")
        .filter(col("attendee_kind").eq(kind))
        .filter(col("attendee_id").eq(id))
        .filter(col("given_at").is_not_null())
        .filter(col("withdrawn_at").is_null()))
}

/// The answers to the question for a consent in the meeting `id`, in the order they were first kept.
pub(crate) async fn answers_in(id: MeetingId) -> laravel::Result<Vec<ConsentRow>> {
    db::table("meeting_consents")
        .filter(col("meeting_id").eq(id))
        .order_by(col("id").asc())
        .get()
        .await
}

/// Those of `answers` that are consents given and not withdrawn.
pub(crate) fn given(answers: &[ConsentRow]) -> Vec<Consent> {
    answers
        .iter()
        .filter(|row| row.answer() == ConsentAnswer::Given)
        .filter_map(|row| {
            Some(Consent {
                attendee: row.attendee(),
                kind: row.kind,
                given_at: row.given_at?,
            })
        })
        .collect()
}

/// What `attendee` answered for `kind`; nothing while they haven't.
pub(crate) fn answer_of(answers: &[ConsentRow], attendee: Attendee, kind: ConsentKind) -> Option<ConsentAnswer> {
    answers
        .iter()
        .find(|row| row.kind == kind && row.attendee() == attendee)
        .map(ConsentRow::answer)
}

/// The proofs of everyone who is still in the meeting `id` and consents to what `records` asks of them, one each.
pub(crate) async fn consenting(id: MeetingId, records: Records) -> laravel::Result<Vec<Consented>> {
    let members = members_of(id).await?;
    let guests: Vec<GuestId> = admitted_guests(id).pluck("id").await?;
    let answers = answers_in(id).await?;
    let given_by = |attendee: Attendee, kind: ConsentKind| {
        answers
            .iter()
            .find(|row| row.kind == kind && row.attendee() == attendee && row.answer() == ConsentAnswer::Given)
            .filter(|_| records.asks(kind))
            .map(|row| row.id)
    };
    let mut consenting: Vec<Consented> = Vec::new();
    for row in &answers {
        let attendee = row.attendee();
        let present = match attendee {
            Attendee::Member(member) => members.contains(&member),
            Attendee::Guest(guest) => guests.contains(&guest),
        };
        if !present || consenting.iter().any(|consent| consent.attendee == attendee) {
            continue;
        }
        let sound = given_by(attendee, ConsentKind::Recording);
        let transcript = given_by(attendee, ConsentKind::Transcript);
        if let Some(consent_id) = sound.or(transcript) {
            consenting.push(Consented {
                consent_id,
                attendee,
                keeps_sound: sound.is_some(),
                transcript_consent_id: transcript,
            });
        }
    }
    Ok(consenting)
}

/// Who gave each of the consents `ids`: one query.
pub(crate) async fn attendees_of(ids: Vec<i64>) -> laravel::Result<Vec<(i64, Attendee)>> {
    let rows: Vec<ConsentRow> = db::table("meeting_consents").filter(col("id").is_in(ids)).get().await?;
    Ok(rows.iter().map(|row| (row.id, row.attendee())).collect())
}

/// Whether the consent `consent_id` is given and not withdrawn.
pub(crate) async fn is_given(consent_id: i64) -> laravel::Result<bool> {
    db::table("meeting_consents")
        .filter(col("id").eq(consent_id))
        .filter(col("given_at").is_not_null())
        .filter(col("withdrawn_at").is_null())
        .exists()
        .await
}

/// Who gave the consent `consent_id`.
pub(crate) async fn attendee_of(consent_id: i64) -> laravel::Result<Option<Attendee>> {
    let row: Option<ConsentRow> = db::table("meeting_consents")
        .filter(col("id").eq(consent_id))
        .first()
        .await?;
    Ok(row.map(|row| row.attendee()))
}

/// `404` unless `attendee` is in the meeting `id`, or answered a question for a consent in it: who left or was taken
/// out withdraws all the same.
pub(crate) async fn may_withdraw(id: MeetingId, attendee: Attendee) -> laravel::Result<()> {
    let answered = is_attending(id, attendee).await? || {
        let (kind, attendee_id) = columns(attendee)?;
        db::table("meeting_consents")
            .filter(col("meeting_id").eq(id))
            .filter(col("attendee_kind").eq(kind))
            .filter(col("attendee_id").eq(attendee_id))
            .exists()
            .await?
    };
    laravel::abort_unless(answered, 404)
}

/// The guests a host let into the meeting `id` and didn't turn away.
fn admitted_guests(id: MeetingId) -> db::Builder {
    db::table("meeting_guests")
        .filter(col("meeting_id").eq(id))
        .filter(col("admitted_at").is_not_null())
        .filter(col("turned_away_at").is_null())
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

/// Whether `attendee` takes part in the meeting `id`, or is a guest a host let in.
async fn is_attending(id: MeetingId, attendee: Attendee) -> laravel::Result<bool> {
    match attendee {
        Attendee::Member(member) => Ok(participant(id, member).await?.is_some()),
        Attendee::Guest(guest) => admitted_guests(id).filter(col("id").eq(guest)).exists().await,
    }
}

/// Keeps `answer` in the consent's history, and tells who hears of it.
async fn changed(
    meeting: &MeetingRow,
    consent_id: i64,
    attendee: Attendee,
    kind: ConsentKind,
    answer: ConsentAnswer,
    by: Option<Member>,
) -> laravel::Result<()> {
    let (by_kind, by_id) = columns(by.map_or(attendee, Attendee::Member))?;
    db::table("meeting_consent_answers")
        .insert(values! {
            consent_id: consent_id,
            answer: answer,
            answered_at: now()?,
            by_kind: by_kind,
            by_id: by_id,
        })
        .await?;
    // That someone declined is theirs alone to know: the others only see that they aren't recorded.
    let recipients = match (answer, attendee) {
        (ConsentAnswer::Declined, Attendee::Member(member)) => vec![member],
        (ConsentAnswer::Declined, Attendee::Guest(_)) => Vec::new(),
        _ => members_of(meeting.id).await?,
    };
    ConsentChanged {
        meeting_id: meeting.id,
        attendee,
        kind,
        given: answer == ConsentAnswer::Given,
        answer,
        by,
        recipients,
    }
    .dispatch()
    .await
}
