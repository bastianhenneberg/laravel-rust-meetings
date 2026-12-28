//! The recordings a meeting keeps: who may listen to them, download and delete them, and their sound, read from any
//! point.
//!
//! Who was in the room while a recording ran may listen to it, the voices of the others who consented included: they
//! heard them then. A scheduled meeting's hosts, and accounts that
//! [may manage recordings](MeetingAbility::ManageRecordings), listen, download and delete. A call or a huddle has no
//! one who leads it: there, whoever started a recording downloads and deletes it.

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, col};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::Serialize;

use crate::consents::attendees_of;
use crate::events::RecordingAccessed;
use crate::media::Media;
use crate::meeting::Role;
use crate::messages::{ONLY_HOSTS, ONLY_WHO_STARTED_IT, RECORDING_RUNNING};
use crate::recordings::{RecordingId, TrackState};
use crate::refused::{not_now, refused};
use crate::rows::{MemberKind, columns_of, is_member, member_from};
use crate::sealing::{FileKey, Sealed};
use crate::storing::{RecordingStore, delete};
use crate::{Attendee, MeetingAbility, MeetingAccount, MeetingId, MeetingKind};

/// Where the sound of a kept recording stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingKeptState"))]
pub enum KeptState {
    /// It still runs.
    Recording,
    /// It is over, and its tracks are being kept and mixed.
    Processing,
    /// Its sound can be listened to.
    Ready,
    /// Nothing of it is kept: nobody who consented spoke, every consent was withdrawn, or every track was lost.
    Empty,
}

/// A recording of a meeting as it is kept, for someone who may listen to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingKeptRecording"))]
pub struct KeptRecording {
    /// The recording's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: RecordingId,
    /// Its meeting.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub meeting_id: MeetingId,
    /// When it started.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub started_at: Timestamp,
    /// When it stopped.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub ended_at: Option<Timestamp>,
    /// How long its sound lasts, once it is mixed.
    #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
    pub duration_ms: Option<i64>,
    /// Where its sound stands.
    pub state: KeptState,
    /// Whether a part of it is lost, such as while the media server was down, or a track it sent without sound.
    pub missing_parts: bool,
    /// Whose sound is kept in it.
    #[cfg_attr(feature = "typescript", ts(type = "Array<string>"))]
    pub recorded: Vec<Attendee>,
    /// When it is deleted, once it is over.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub deleted_at: Option<Timestamp>,
    /// Whether the viewer may download and delete it.
    pub can_manage: bool,
}

/// What `account` may do with the recordings of a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Listen to, download and delete all of them.
    All,
    /// Listen to those `Member` was in the room for.
    Heard(Member),
    /// In a call or a huddle: listen to those `Member` was in the room for, and download and delete those they started.
    Shared(Member),
}

impl Reach {
    /// Whether it may download and delete what `started_by` started.
    pub(crate) fn manages(self, started_by: Option<Member>) -> bool {
        match self {
            Self::All => true,
            Self::Heard(_) => false,
            Self::Shared(member) => started_by == Some(member),
        }
    }

    /// Refuses to download and delete what `started_by` started unless it [may](Self::manages).
    pub(crate) fn check_manages(self, started_by: Option<Member>) -> laravel::Result<()> {
        if self.manages(started_by) {
            Ok(())
        } else {
            Err(self.refusal())
        }
    }

    fn refusal(self) -> laravel::Error {
        refused(match self {
            Self::Shared(_) => ONLY_WHO_STARTED_IT,
            Self::All | Self::Heard(_) => ONLY_HOSTS,
        })
    }

    /// Whom it lets listen to and read only what they were in the room for; nobody when it reaches everything.
    pub(crate) const fn only_heard_by(self) -> Option<Member> {
        match self {
            Self::All => None,
            Self::Heard(member) | Self::Shared(member) => Some(member),
        }
    }
}

/// What `account` may do with the recordings of the meeting `id`: `404` when nothing, so that a meeting or a recording
/// someone may not hear of looks like none.
pub(crate) async fn reach(id: MeetingId, account: &impl MeetingAccount) -> laravel::Result<Reach> {
    if account.may(MeetingAbility::ManageRecordings).await? {
        return Ok(Reach::All);
    }
    let place: Place = db::table("meeting_participants")
        .select(["meeting_participants.role", "meetings.kind"])
        .join(
            "meetings",
            col("meetings.id").eq(col("meeting_participants.meeting_id")),
        )
        .filter(col("meeting_participants.meeting_id").eq(id))
        .filter(is_member(account.member(), "meeting_participants.member")?)
        .first()
        .await?
        .or_abort(404)?;
    reach_as(place.kind, place.role, account).await
}

/// How someone takes part in a meeting.
#[derive(FromRow)]
struct Place {
    role: Role,
    kind: MeetingKind,
}

/// What `account`, taking part as `role` in a meeting of `kind`, may do with its recordings.
pub(crate) async fn reach_as(kind: MeetingKind, role: Role, account: &impl MeetingAccount) -> laravel::Result<Reach> {
    if (kind == MeetingKind::Scheduled && role == Role::Host)
        || account.may(MeetingAbility::Moderate).await?
        || account.may(MeetingAbility::ManageRecordings).await?
    {
        return Ok(Reach::All);
    }
    Ok(if kind == MeetingKind::Scheduled {
        Reach::Heard(account.member())
    } else {
        Reach::Shared(account.member())
    })
}

/// `404` unless `account` takes part in the meeting `id` or [may manage recordings](MeetingAbility::ManageRecordings),
/// [`Refused`](crate::Refused) unless they host it or may, or recorded something of a call or a huddle: what a tool
/// checks before it reads its input, and who withdraws someone's consent on their request.
pub(crate) async fn manages_recordings(id: MeetingId, account: &impl MeetingAccount) -> laravel::Result<()> {
    match reach(id, account).await? {
        Reach::All => Ok(()),
        Reach::Shared(member) if recorded_by(id, member).await? => Ok(()),
        reach => Err(reach.refusal()),
    }
}

/// Whether `member` started something that is kept of the meeting `id`: a recording, or a transcript that outlived it.
async fn recorded_by(id: MeetingId, member: Member) -> laravel::Result<bool> {
    let started = |table: &str| -> laravel::Result<db::Builder> {
        Ok(db::table(table)
            .filter(col("meeting_id").eq(id))
            .filter(is_member(member, "started_by")?))
    };
    Ok(started("meeting_recordings")?.exists().await? || started("meeting_transcripts")?.exists().await?)
}

/// Only the recordings `reach` may listen to.
fn heard(query: db::Builder, reach: Reach) -> laravel::Result<db::Builder> {
    let Some(member) = reach.only_heard_by() else {
        return Ok(query);
    };
    let (kind, member_id): (MemberKind, i64) = columns_of(member)?;
    let listening = db::table("meeting_recording_listeners")
        .select(["recording_id"])
        .filter(col("member_kind").eq(kind))
        .filter(col("member_id").eq(member_id));
    Ok(query.filter(col("id").is_in(listening)))
}

#[derive(FromRow)]
struct KeptRow {
    id: RecordingId,
    meeting_id: MeetingId,
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
    duration_ms: Option<i64>,
    mix_file: Option<String>,
    needs_mix: bool,
    started_by_kind: MemberKind,
    started_by_id: i64,
}

impl KeptRow {
    const fn started_by(&self) -> Member {
        member_from(self.started_by_kind, self.started_by_id)
    }
}

#[derive(FromRow)]
struct TrackOfRow {
    recording_id: RecordingId,
    consent_id: i64,
    state: TrackState,
    capture_id: Option<String>,
}

/// The recordings of the meeting `id` that `viewer` may listen to, the newest first: four queries, however many there
/// are.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `viewer` neither takes part in it nor
///   [may manage recordings](MeetingAbility::ManageRecordings).
/// - The database's error.
pub async fn recordings_of(id: MeetingId, viewer: &impl MeetingAccount) -> laravel::Result<Vec<KeptRecording>> {
    recordings_in(id, reach(id, viewer).await?).await
}

/// The recordings of the meeting `id` that `reach` may listen to, the newest first.
pub(crate) async fn recordings_in(id: MeetingId, reach: Reach) -> laravel::Result<Vec<KeptRecording>> {
    let rows = heard(db::table("meeting_recordings").filter(col("meeting_id").eq(id)), reach)?
        .order_by(col("id").desc())
        .get()
        .await?;
    kept(rows, reach).await
}

/// What the lists of every recording and every transcript, and a search through them, show of a meeting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRecorded"))]
pub(crate) struct RecordedMeeting {
    /// The meeting's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub(crate) id: MeetingId,
    /// Its title, when it has one.
    pub(crate) title: Option<String>,
    /// A huddle, a scheduled meeting or a call.
    pub(crate) kind: MeetingKind,
}

/// The meetings `ids`, as those lists show them: one query.
pub(crate) async fn titles_of(ids: Vec<MeetingId>) -> laravel::Result<Vec<RecordedMeeting>> {
    db::table("meetings")
        .select(["id", "title", "kind"])
        .filter(col("id").is_in(ids))
        .get()
        .await
}

/// How many recordings of all meetings [`all_recordings`] lists at once.
pub const RECORDINGS_PER_PAGE: u64 = 50;

/// A page of the recordings of every meeting, the newest first, before the recording `before` if given, for an account
/// that [may manage recordings](MeetingAbility::ManageRecordings): three queries.
///
/// # Errors
///
/// - [`Refused`](crate::Refused) (`403`) for anyone else.
/// - The database's error.
pub async fn all_recordings(
    viewer: &impl MeetingAccount,
    before: Option<RecordingId>,
) -> laravel::Result<Vec<KeptRecording>> {
    if !viewer.may(MeetingAbility::ManageRecordings).await? {
        return Err(refused(ONLY_HOSTS));
    }
    let mut query = db::table("meeting_recordings");
    if let Some(before) = before {
        query = query.filter(col("id").lt(before));
    }
    let rows = query
        .order_by(col("id").desc())
        .limit(RECORDINGS_PER_PAGE)
        .get()
        .await?;
    kept(rows, Reach::All).await
}

async fn kept(rows: Vec<KeptRow>, reach: Reach) -> laravel::Result<Vec<KeptRecording>> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<RecordingId> = rows.iter().map(|row| row.id).collect();
    let tracks: Vec<TrackOfRow> = db::table("meeting_recording_tracks")
        .select(["recording_id", "consent_id", "state", "capture_id"])
        .filter(col("recording_id").is_in(ids))
        .filter(col("withdrawn_at").is_null())
        .filter(col("keeps_sound").eq(true))
        .order_by(col("id").asc())
        .get()
        .await?;
    let mut consents: Vec<i64> = tracks.iter().map(|track| track.consent_id).collect();
    consents.sort_unstable();
    consents.dedup();
    let attendees = attendees_of(consents).await?;
    let store = laravel::resolve::<Media>().await?;
    let retention = store.store().map(|store| i64::from(store.retention().get()) * 24);
    Ok(rows
        .into_iter()
        .map(|row| {
            let own: Vec<&TrackOfRow> = tracks.iter().filter(|track| track.recording_id == row.id).collect();
            let mut recorded: Vec<Attendee> = own
                .iter()
                .filter(|track| track.state == TrackState::Stored)
                .filter_map(|track| attendees.iter().find(|(id, _)| *id == track.consent_id))
                .map(|(_, attendee)| *attendee)
                .collect();
            recorded.dedup();
            let unsettled = own.iter().any(|track| {
                matches!(
                    track.state,
                    TrackState::Starting | TrackState::Waiting | TrackState::Recording | TrackState::Ended
                )
            });
            let state = match (row.ended_at, &row.mix_file) {
                (None, _) => KeptState::Recording,
                _ if unsettled || row.needs_mix => KeptState::Processing,
                (Some(_), Some(_)) => KeptState::Ready,
                (Some(_), None) => KeptState::Empty,
            };
            KeptRecording {
                can_manage: reach.manages(Some(row.started_by())),
                id: row.id,
                meeting_id: row.meeting_id,
                started_at: row.started_at,
                ended_at: row.ended_at,
                duration_ms: row.duration_ms,
                state,
                missing_parts: own.iter().any(|track| {
                    track.state == TrackState::Lost || (track.state == TrackState::Failed && track.capture_id.is_some())
                }),
                recorded,
                deleted_at: row
                    .ended_at
                    .zip(retention)
                    .and_then(|(ended, hours)| ended.checked_add(hours.hours()).ok()),
            }
        })
        .collect())
}

/// Deletes the recording `recording` of the meeting `id` with all its files, as `by`.
///
/// # Errors
///
/// - `404` when the meeting or the recording isn't there, or `by` neither takes part in the meeting nor
///   [may manage recordings](MeetingAbility::ManageRecordings).
/// - [`Refused`](crate::Refused) (`403`) when `by` takes part but doesn't host it, or didn't start this recording of a
///   call or a huddle.
/// - [`NotNow`](crate::NotNow) (`409`) while it runs.
/// - The database's error, or the disk's.
pub async fn delete_recording(id: MeetingId, recording: RecordingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    let reach = reach(id, by).await?;
    let row: KeptRow = heard(db::table("meeting_recordings"), reach)?
        .filter(col("id").eq(recording))
        .filter(col("meeting_id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    reach.check_manages(Some(row.started_by()))?;
    if row.ended_at.is_none() {
        return Err(not_now(RECORDING_RUNNING));
    }
    let media = laravel::resolve::<Media>().await?;
    let store: &RecordingStore = media.store().or_abort(404)?;
    delete(id, recording, Some(by.member()), store).await
}

#[derive(FromRow)]
struct SoundRow {
    started_by_kind: MemberKind,
    started_by_id: i64,
    mix_file: Option<String>,
    mix_key: Option<Encrypted<String>>,
}

/// A part of a file, as a `Range` header asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// All of it: no range, one that isn't understood, or several, which a player doesn't ask for.
    All,
    /// From the first byte to the last, both included.
    Part(u64, u64),
    /// Nothing the file has.
    Beyond,
}

/// The part of a file of `len` bytes that the `Range` header `range` asks for, as RFC 9110 reads it: one range of
/// bytes, `a-b`, `a-` or `-n`, its unit in any case; one whose last byte comes before its first is ignored.
pub(crate) fn asked(range: Option<&str>, len: u64) -> Asked {
    let Some(spec) = range.map(str::trim).and_then(|range| {
        range
            .get(..6)
            .filter(|unit| unit.eq_ignore_ascii_case("bytes="))
            .map(|_| &range[6..])
    }) else {
        return Asked::All;
    };
    if spec.contains(',') {
        return Asked::All;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return Asked::All;
    };
    let (first, last) = (first.trim(), last.trim());
    match (first.parse::<u64>(), last.parse::<u64>()) {
        (Ok(first), Ok(last)) if last < first => Asked::All,
        (Ok(first), _) if first >= len => Asked::Beyond,
        (Ok(first), Ok(last)) if last >= first => Asked::Part(first, last.min(len - 1)),
        (Ok(first), Err(_)) if last.is_empty() => Asked::Part(first, len - 1),
        (Err(_), Ok(0)) if first.is_empty() => Asked::Beyond,
        (Err(_), Ok(suffix)) if first.is_empty() => Asked::Part(len.saturating_sub(suffix), len - 1),
        _ => Asked::All,
    }
}

/// The sound of the recording `recording` of the meeting `id` for `viewer`, from the part a `Range` header asks for:
/// with `download`, as a file to keep. The right and the recording are checked before a byte is read, on every request.
pub(crate) async fn sound(
    id: MeetingId,
    recording: RecordingId,
    viewer: &impl MeetingAccount,
    range: Option<&str>,
    download: bool,
) -> laravel::Result<Response> {
    let reach = reach(id, viewer).await?;
    let row: SoundRow = heard(db::table("meeting_recordings"), reach)?
        .select(["started_by_kind", "started_by_id", "mix_file", "mix_key"])
        .filter(col("id").eq(recording))
        .filter(col("meeting_id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    if download {
        reach.check_manages(Some(member_from(row.started_by_kind, row.started_by_id)))?;
    }
    let (Some(file), Some(key)) = (row.mix_file, row.mix_key) else {
        return Err(laravel::abort(404));
    };
    let media = laravel::resolve::<Media>().await?;
    let path = media.store().or_abort(404)?.store_path(&file)?;
    let key = key.as_str().to_owned();
    let sealed = laravel::task::spawn_blocking(move || Sealed::open(&path, &FileKey::from_text(&key)?)).await??;
    let len = sealed.len();
    let part = if len == 0 { Asked::All } else { asked(range, len) };
    let (first, last) = match part {
        Asked::Beyond => {
            return Ok(Response::new("")
                .with_status(StatusCode::RANGE_NOT_SATISFIABLE)
                .with_header("content-range", format!("bytes */{len}")));
        }
        Asked::Part(first, last) => (first, last),
        Asked::All => (0, len.saturating_sub(1)),
    };
    if download || first == 0 {
        RecordingAccessed {
            meeting_id: id,
            recording_id: recording,
            by: viewer.member(),
            downloaded: download,
        }
        .dispatch()
        .await?;
    }
    let length = if len == 0 { 0 } else { last - first + 1 };
    let mut response = laravel::http::Streamed::channel(async move |sender| {
        let mut sealed = sealed;
        let mut at = first;
        while at <= last && length > 0 {
            let (back, chunk) = laravel::task::spawn_blocking(move || {
                let chunk = sealed.read_at(at, last - at + 1);
                (sealed, chunk)
            })
            .await?;
            sealed = back;
            let chunk = chunk?;
            at += chunk.len() as u64;
            sender.send(chunk).await?;
        }
        Ok(())
    })
    .content_type("audio/ogg")
    .into_response()
    .with_header("content-length", length.to_string())
    .with_header("accept-ranges", "bytes")
    .with_header("cache-control", "private, no-store")
    .with_header("x-content-type-options", "nosniff");
    if matches!(part, Asked::Part(..)) {
        response = response
            .with_status(StatusCode::PARTIAL_CONTENT)
            .with_header("content-range", format!("bytes {first}-{last}/{len}"));
    }
    if download {
        response = response.with_header(
            "content-disposition",
            format!("attachment; filename=\"recording-{}.ogg\"", recording.get()),
        );
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_read_as_rfc_9110_says() {
        assert_eq!(asked(None, 100), Asked::All);
        assert_eq!(asked(Some("bytes=0-"), 100), Asked::Part(0, 99));
        assert_eq!(asked(Some("bytes=10-19"), 100), Asked::Part(10, 19));
        assert_eq!(asked(Some("bytes=90-500"), 100), Asked::Part(90, 99));
        assert_eq!(asked(Some("bytes=-30"), 100), Asked::Part(70, 99));
        assert_eq!(asked(Some("bytes=-300"), 100), Asked::Part(0, 99));
        assert_eq!(asked(Some("bytes=100-"), 100), Asked::Beyond);
        assert_eq!(asked(Some("bytes=-0"), 100), Asked::Beyond);
        assert_eq!(asked(Some("bytes=0-1,5-6"), 100), Asked::All);
        assert_eq!(asked(Some("bytes=20-10"), 100), Asked::All);
        assert_eq!(asked(Some("bytes=100-50"), 100), Asked::All);
        assert_eq!(asked(Some("Bytes=10-19"), 100), Asked::Part(10, 19));
        assert_eq!(asked(Some("items=0-1"), 100), Asked::All);
        assert_eq!(asked(Some("bytes=x-"), 100), Asked::All);
    }
}
