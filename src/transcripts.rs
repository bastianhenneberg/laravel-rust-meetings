//! The transcripts a meeting keeps: one for each recording that asked for it, its lines in the order they were said,
//! each under the name of whoever said it; who may read, search, download and delete them; and that they go when
//! their time is up, a host deletes them, or someone withdraws their consent.
//!
//! Who was in the room while a recording ran may read its transcript, as they may listen to its sound, and for as long
//! as it is kept: a year by default, a month for the sound. A scheduled meeting's hosts, and accounts that
//! [may manage recordings](MeetingAbility::ManageRecordings), read every one and delete it; one of a call or a huddle,
//! whoever started its recording deletes.

use std::fmt::Write as _;

use laravel::Newtype;
use laravel::db::{self, Condition, Driver, FromRow, col, values};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::{Deserialize, Serialize};

use crate::events::{TranscriptAccessed, TranscriptDeleted, TranscriptLinesDeleted, TranscriptReady};
use crate::expiring::abandoned;
use crate::kept::{Reach, reach};
use crate::locking::{ATTEMPTS, locked, locked_if_there, now};
use crate::meeting::Role;
use crate::messages::{QUERY_TOO_LONG, TRANSCRIPT_RUNNING};
use crate::recordings::RecordingId;
use crate::refused::{invalid, not_now};
use crate::rows::{MemberKind, ParticipantRow, columns_of, member_from};
use crate::storing::RetentionDays;
use crate::transcribing::TranscriptState;
use crate::{Attendee, GuestId, MeetingAbility, MeetingAccount, MeetingId, MeetingKind};

/// The key of a meeting's transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct TranscriptId(i64);

impl TranscriptId {
    /// The key `id`.
    #[must_use]
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    /// The key as a number.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

/// The most characters one line of a transcript keeps.
pub const MAX_LINE_CHARS: usize = 2000;

/// The most characters a search of transcripts reads.
pub const MAX_QUERY_CHARS: usize = 200;

/// How many lines a search of transcripts finds at once.
pub const TRANSCRIPT_HITS_PER_PAGE: u64 = 50;

/// How long transcripts are kept, as the application chose: a year unless it chose otherwise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TranscriptRetention(pub(crate) RetentionDays);

impl Default for TranscriptRetention {
    fn default() -> Self {
        Self(RetentionDays::YEAR)
    }
}

/// Where a transcript stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingTranscriptState"))]
pub enum TranscriptStatus {
    /// Its recording still runs, or a track of it is still being written down.
    Writing,
    /// Every track is written down, or given up.
    Ready,
}

/// Whose words a transcript keeps, under the name they had in the meeting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingTranscriptSpeaker"))]
pub struct Speaker {
    /// The speaker's key in the transcript.
    pub id: i64,
    /// Their name.
    pub name: String,
}

/// A transcript of a meeting, for someone who may read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingTranscript"))]
pub struct Transcript {
    /// The transcript's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: TranscriptId,
    /// Its meeting.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub meeting_id: MeetingId,
    /// When its recording started: every line counts from then.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub started_at: Timestamp,
    /// When its recording stopped.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub ended_at: Option<Timestamp>,
    /// Where it stands.
    pub state: TranscriptStatus,
    /// How many tracks are still to be written down.
    pub waiting_parts: u32,
    /// How many tracks couldn't be written down.
    pub missing_parts: i32,
    /// Whose words it keeps.
    pub speakers: Vec<Speaker>,
    /// When it is deleted, once its recording stopped.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub deleted_at: Option<Timestamp>,
    /// Whether the viewer may delete it.
    pub can_manage: bool,
}

/// A line of a transcript: what one speaker said, from when to when, counted from the start of the recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingTranscriptLine"))]
pub struct TranscriptLine {
    /// The line's key.
    pub id: i64,
    /// Who said it, as [`Transcript::speakers`] names them.
    pub speaker_id: i64,
    /// From when, in milliseconds.
    pub start_ms: i64,
    /// Until when.
    pub end_ms: i64,
    /// What they said.
    pub text: String,
}

/// A line a search found, with where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingTranscriptHit"))]
pub struct TranscriptHit {
    /// The line.
    pub line: TranscriptLine,
    /// Who said it.
    pub speaker: String,
    /// Its transcript.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub transcript_id: TranscriptId,
    /// Its meeting.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub meeting_id: MeetingId,
    /// The meeting's title, when it has one.
    pub title: Option<String>,
    /// When the recording started.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub started_at: Timestamp,
}

#[derive(FromRow)]
pub(crate) struct TranscriptRow {
    pub(crate) id: TranscriptId,
    meeting_id: MeetingId,
    recording_id: Option<RecordingId>,
    pub(crate) started_at: Timestamp,
    ended_at: Option<Timestamp>,
    ready_at: Option<Timestamp>,
    pub(crate) missing_parts: i32,
    started_by_kind: Option<MemberKind>,
    started_by_id: Option<i64>,
}

impl TranscriptRow {
    /// Who started its recording, unless it is from before that was kept.
    fn started_by(&self) -> Option<Member> {
        self.started_by_kind
            .zip(self.started_by_id)
            .map(|(kind, id)| member_from(kind, id))
    }
}

/// Opens the transcript of `recording` in the meeting `id`, which `started_by` starts at `started_at`.
pub(crate) async fn begin(
    id: MeetingId,
    recording: RecordingId,
    started_by: Member,
    started_at: Timestamp,
) -> laravel::Result<()> {
    let (started_by_kind, started_by_id) = columns_of(started_by)?;
    db::table("meeting_transcripts")
        .insert(values! {
            meeting_id: id,
            recording_id: recording,
            started_by_kind: started_by_kind,
            started_by_id: started_by_id,
            started_at: started_at,
        })
        .await
        .map(drop)
}

/// Keeps that `recording` of the meeting `id`, whose row the caller locked, stopped: its transcript is kept for a year
/// from now.
pub(crate) async fn end(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    db::table("meeting_transcripts")
        .filter(col("recording_id").eq(recording))
        .filter(col("ended_at").is_null())
        .update(values! { ended_at: now()? })
        .await?;
    settle(id, recording).await
}

/// Keeps that a member was in the room while `recording` ran: they may read its transcript.
pub(crate) async fn reading(recording: RecordingId, kind: MemberKind, member_id: i64) -> laravel::Result<()> {
    let Some(transcript) = of_recording(recording).await? else {
        return Ok(());
    };
    db::table("meeting_transcript_readers")
        .insert_or_ignore(values! { transcript_id: transcript.id, member_kind: kind, member_id: member_id })
        .await
        .map(drop)
}

/// Marks the transcript of `recording` in the meeting `id`, whose row the caller locked, as ready, once its recording
/// stopped and no track of it waits to be written down.
pub(crate) async fn settle(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    #[derive(FromRow)]
    struct Named {
        kind: MeetingKind,
        title: Option<String>,
    }
    let waiting = db::table("meeting_recording_tracks")
        .filter(col("recording_id").eq(recording))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .exists()
        .await?;
    if waiting {
        return Ok(());
    }
    let Some(transcript) = of_recording(recording).await? else {
        return Ok(());
    };
    if transcript.ended_at.is_none() || transcript.ready_at.is_some() {
        return Ok(());
    }
    db::table("meeting_transcripts")
        .filter(col("id").eq(transcript.id))
        .update(values! { ready_at: now()? })
        .await?;
    let Named { kind, title } = db::table("meetings")
        .select(["kind", "title"])
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    TranscriptReady {
        meeting_id: id,
        title,
        transcript_id: transcript.id,
        missing_parts: transcript.missing_parts,
        recipients: told_of(id, kind, transcript.id).await?,
    }
    .dispatch()
    .await
}

/// Who hears that `transcript` of the meeting `id`, one of `kind`, is ready: a scheduled meeting's hosts, and who was in
/// the room and still takes part.
async fn told_of(id: MeetingId, kind: MeetingKind, transcript: TranscriptId) -> laravel::Result<Vec<Member>> {
    let read_it: Vec<ReaderRow> = db::table("meeting_transcript_readers")
        .select(["member_kind", "member_id"])
        .filter(col("transcript_id").eq(transcript))
        .get()
        .await?;
    let participants: Vec<ParticipantRow> = db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .order_by(col("id").asc())
        .get()
        .await?;
    Ok(participants
        .iter()
        .filter(|own| {
            (kind == MeetingKind::Scheduled && own.role == Role::Host)
                || read_it
                    .iter()
                    .any(|reader| member_from(reader.member_kind, reader.member_id) == own.member())
        })
        .map(ParticipantRow::member)
        .collect())
}

#[derive(FromRow)]
struct ReaderRow {
    member_kind: MemberKind,
    member_id: i64,
}

/// Takes back that the transcript of `recording` is ready: a part of it waits to be written down again.
pub(crate) async fn unsettle(recording: RecordingId) -> laravel::Result<()> {
    db::table("meeting_transcripts")
        .filter(col("recording_id").eq(recording))
        .update(values! { ready_at: None::<Timestamp> })
        .await
        .map(drop)
}

/// The transcript of `recording`, when it asked for one.
pub(crate) async fn of_recording(recording: RecordingId) -> laravel::Result<Option<TranscriptRow>> {
    db::table("meeting_transcripts")
        .filter(col("recording_id").eq(recording))
        .first()
        .await
}

/// The key of `attendee` as a speaker of the transcript `transcript`, kept under `name` the first time.
pub(crate) async fn speaker(transcript: TranscriptId, attendee: Attendee, name: &str) -> laravel::Result<i64> {
    let (kind, attendee_id) = attendee_columns(attendee)?;
    let speakers = db::table("meeting_transcript_speakers");
    speakers
        .clone()
        .insert_or_ignore(values! {
            transcript_id: transcript,
            attendee_kind: kind,
            attendee_id: attendee_id,
            name: name,
        })
        .await?;
    speakers
        .filter(col("transcript_id").eq(transcript))
        .filter(col("attendee_kind").eq(kind))
        .filter(col("attendee_id").eq(attendee_id))
        .value("id")
        .await?
        .ok_or_else(|| laravel::Error::msg("a speaker of a transcript went missing"))
}

/// How an attendee is kept in the columns `attendee_kind` and `attendee_id` of a speaker.
fn attendee_columns(attendee: Attendee) -> laravel::Result<(&'static str, i64)> {
    match attendee {
        Attendee::Member(member) => {
            let (kind, id) = columns_of(member)?;
            Ok((
                match kind {
                    MemberKind::Person => "person",
                    MemberKind::Agent => "agent",
                },
                id,
            ))
        }
        Attendee::Guest(guest) => Ok(("guest", guest.get())),
    }
}

/// The name `attendee` has in the meeting `id`: as the application shows a member, a guest's own.
pub(crate) async fn name_of(id: MeetingId, attendee: Attendee) -> laravel::Result<String> {
    let name = match attendee {
        Attendee::Member(member) => laravel_rust_chat::profiled(&[member])
            .await?
            .first()
            .map(|profiled| profiled.profile().name.clone()),
        Attendee::Guest(guest) => guest_name(id, guest).await?,
    };
    Ok(name.unwrap_or_default())
}

async fn guest_name(id: MeetingId, guest: GuestId) -> laravel::Result<Option<String>> {
    db::table("meeting_guests")
        .filter(col("meeting_id").eq(id))
        .filter(col("id").eq(guest))
        .value("name")
        .await
}

/// Deletes every line `attendee` said in the transcripts of the meeting `id`, whose row the caller locked, and their
/// name with them; `by` withdrew their consent for them.
pub(crate) async fn forget_lines_of(id: MeetingId, attendee: Attendee, by: Option<Member>) -> laravel::Result<()> {
    #[derive(FromRow)]
    struct SpokenIn {
        id: i64,
        transcript_id: TranscriptId,
    }
    let (kind, attendee_id) = attendee_columns(attendee)?;
    let transcripts = db::table("meeting_transcripts")
        .select(["id"])
        .filter(col("meeting_id").eq(id));
    let spoken: Vec<SpokenIn> = db::table("meeting_transcript_speakers")
        .select(["id", "transcript_id"])
        .filter(col("transcript_id").is_in(transcripts))
        .filter(col("attendee_kind").eq(kind))
        .filter(col("attendee_id").eq(attendee_id))
        .order_by(col("id").asc())
        .get()
        .await?;
    if spoken.is_empty() {
        return Ok(());
    }
    let speakers: Vec<i64> = spoken.iter().map(|speaker| speaker.id).collect();
    // The lines first: MySQL and MariaDB check a cascade per row, and the order keeps that short.
    db::table("meeting_transcript_lines")
        .filter(col("speaker_id").is_in(speakers.clone()))
        .delete()
        .await?;
    db::table("meeting_transcript_speakers")
        .filter(col("id").is_in(speakers))
        .delete()
        .await?;
    for speaker in spoken {
        TranscriptLinesDeleted {
            meeting_id: id,
            transcript_id: speaker.transcript_id,
            attendee,
            by,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Only the transcripts `reach` may read.
fn readable(query: db::Builder, reach: Reach) -> laravel::Result<db::Builder> {
    let Some(member) = reach.only_heard_by() else {
        return Ok(query);
    };
    Ok(query.filter(col("meeting_transcripts.id").is_in(read_by(member)?)))
}

/// The transcripts `member` was in the room for.
fn read_by(member: Member) -> laravel::Result<db::Builder> {
    let (kind, member_id) = columns_of(member)?;
    Ok(db::table("meeting_transcript_readers")
        .select(["transcript_id"])
        .filter(col("member_kind").eq(kind))
        .filter(col("member_id").eq(member_id)))
}

/// The transcripts of the meeting `id` that `viewer` may read, the newest first: five queries, however many there are.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `viewer` neither takes part in it nor
///   [may manage recordings](MeetingAbility::ManageRecordings).
/// - The database's error.
pub async fn transcripts_of(id: MeetingId, viewer: &impl MeetingAccount) -> laravel::Result<Vec<Transcript>> {
    transcripts_in(id, reach(id, viewer).await?).await
}

/// The transcripts of the meeting `id` that `reach` may read, the newest first.
pub(crate) async fn transcripts_in(id: MeetingId, reach: Reach) -> laravel::Result<Vec<Transcript>> {
    let rows: Vec<TranscriptRow> = readable(
        db::table("meeting_transcripts").filter(col("meeting_transcripts.meeting_id").eq(id)),
        reach,
    )?
    .order_by(col("id").desc())
    .get()
    .await?;
    described(rows, reach).await
}

/// `rows` as `reach` sees them, and which of them it may delete: three queries, however many there are.
async fn described(rows: Vec<TranscriptRow>, reach: Reach) -> laravel::Result<Vec<Transcript>> {
    #[derive(FromRow)]
    struct SpeakerRow {
        id: i64,
        transcript_id: TranscriptId,
        name: String,
    }
    #[derive(FromRow)]
    struct WaitingRow {
        recording_id: RecordingId,
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<TranscriptId> = rows.iter().map(|row| row.id).collect();
    let speakers: Vec<SpeakerRow> = db::table("meeting_transcript_speakers")
        .select(["id", "transcript_id", "name"])
        .filter(col("transcript_id").is_in(ids))
        .order_by(col("id").asc())
        .get()
        .await?;
    let recordings: Vec<RecordingId> = rows.iter().filter_map(|row| row.recording_id).collect();
    let waiting: Vec<WaitingRow> = db::table("meeting_recording_tracks")
        .select(["recording_id"])
        .filter(col("recording_id").is_in(recordings))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .get()
        .await?;
    let retention = laravel::resolve::<TranscriptRetention>().await?;
    let hours = i64::from(retention.0.get()) * 24;
    Ok(rows
        .into_iter()
        .map(|row| {
            let waiting_parts = waiting
                .iter()
                .filter(|track| Some(track.recording_id) == row.recording_id)
                .count();
            Transcript {
                can_manage: reach.manages(row.started_by()),
                id: row.id,
                meeting_id: row.meeting_id,
                started_at: row.started_at,
                ended_at: row.ended_at,
                state: if row.ready_at.is_some() {
                    TranscriptStatus::Ready
                } else {
                    TranscriptStatus::Writing
                },
                waiting_parts: u32::try_from(waiting_parts).unwrap_or(u32::MAX),
                missing_parts: row.missing_parts,
                speakers: speakers
                    .iter()
                    .filter(|speaker| speaker.transcript_id == row.id)
                    .map(|speaker| Speaker {
                        id: speaker.id,
                        name: speaker.name.clone(),
                    })
                    .collect(),
                deleted_at: row.ended_at.and_then(|ended| ended.checked_add(hours.hours()).ok()),
            }
        })
        .collect())
}

/// The transcript `transcript` of the meeting `id` as `reach` may read it; `404` when it isn't there or isn't theirs
/// to read.
async fn readable_row(id: MeetingId, transcript: TranscriptId, reach: Reach) -> laravel::Result<TranscriptRow> {
    readable(db::table("meeting_transcripts"), reach)?
        .filter(col("meeting_transcripts.id").eq(transcript))
        .filter(col("meeting_transcripts.meeting_id").eq(id))
        .first()
        .await?
        .or_abort(404)
}

/// The words of a search: at most [`MAX_QUERY_CHARS`] characters, its spaces around dropped; nothing for none.
fn words_of(query: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(words) = query.map(str::trim).filter(|words| !words.is_empty()) else {
        return Ok(None);
    };
    if words.chars().count() > MAX_QUERY_CHARS {
        return Err(invalid("query", QUERY_TOO_LONG));
    }
    Ok(Some(words.to_owned()))
}

/// The condition that a line has `words`, as the database can find them.
fn finds(words: &str, driver: Driver) -> Condition {
    let column = "meeting_transcript_lines.text";
    match driver {
        Driver::Postgres => db::search([column], words).language("german").websearch().into(),
        Driver::MySql | Driver::MariaDb => db::search([column], words).into(),
        Driver::Sqlite => words
            .split_whitespace()
            .map(|word| col(column).contains(word))
            .reduce(|all, next| all & next)
            .unwrap_or_else(|| col(column).is_not_null()),
    }
}

/// The lines of the transcript `transcript` of the meeting `id` for `viewer`, in the order they were said; with
/// `query`, only those that have its words. Reading it is kept in the log, its words aren't.
///
/// # Errors
///
/// - `404` when the meeting or the transcript isn't there, or `viewer` may not read it.
/// - A validation error (`422`) under `query` for more than [`MAX_QUERY_CHARS`] characters.
/// - The database's error.
pub async fn read_transcript(
    id: MeetingId,
    transcript: TranscriptId,
    viewer: &impl MeetingAccount,
    query: Option<&str>,
) -> laravel::Result<Vec<TranscriptLine>> {
    let reach = reach(id, viewer).await?;
    readable_row(id, transcript, reach).await?;
    let words = words_of(query)?;
    let lines = lines_of(transcript, words.as_deref()).await?;
    TranscriptAccessed {
        meeting_id: id,
        transcript_id: transcript,
        by: viewer.member(),
        downloaded: false,
    }
    .dispatch()
    .await?;
    Ok(lines)
}

async fn lines_of(transcript: TranscriptId, words: Option<&str>) -> laravel::Result<Vec<TranscriptLine>> {
    let mut query = db::table("meeting_transcript_lines")
        .select([
            "meeting_transcript_lines.id",
            "meeting_transcript_lines.speaker_id",
            "meeting_transcript_lines.start_ms",
            "meeting_transcript_lines.end_ms",
            "meeting_transcript_lines.text",
        ])
        .filter(col("meeting_transcript_lines.transcript_id").eq(transcript));
    if let Some(words) = words {
        query = query.filter(finds(words, db::default_connection()?.driver()));
    }
    query
        .order_by(col("meeting_transcript_lines.start_ms").asc())
        .order_by(col("meeting_transcript_lines.id").asc())
        .get()
        .await
}

/// The time `ms` from the start of a recording, as `hh:mm:ss`.
#[must_use]
pub fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// The transcript `transcript` of the meeting `id` as text for `viewer` to download, a line each as
/// `[hh:mm:ss] Name: words`. Downloading it is kept in the log.
///
/// # Errors
///
/// - `404` when the meeting or the transcript isn't there, or `viewer` may not read it.
/// - The database's error.
pub async fn transcript_text(
    id: MeetingId,
    transcript: TranscriptId,
    viewer: &impl MeetingAccount,
) -> laravel::Result<String> {
    let reach = reach(id, viewer).await?;
    readable_row(id, transcript, reach).await?;
    let title: Option<String> = db::table("meetings").filter(col("id").eq(id)).value("title").await?;
    let speakers: Vec<Speaker> = db::table("meeting_transcript_speakers")
        .select(["id", "name"])
        .filter(col("transcript_id").eq(transcript))
        .get()
        .await?;
    let lines = lines_of(transcript, None).await?;
    let mut text = String::new();
    if let Some(title) = title {
        let _ = writeln!(text, "{title}\n");
    }
    for line in &lines {
        let name = speakers
            .iter()
            .find(|speaker| speaker.id == line.speaker_id)
            .map_or("", |speaker| speaker.name.as_str());
        let _ = writeln!(text, "[{}] {name}: {}", clock(line.start_ms), line.text);
    }
    TranscriptAccessed {
        meeting_id: id,
        transcript_id: transcript,
        by: viewer.member(),
        downloaded: true,
    }
    .dispatch()
    .await?;
    Ok(text)
}

/// A page of the lines of every transcript `viewer` may read that have the words `query`, the newest first, before
/// the line `before` if given: four queries.
///
/// Reading a transcript through the search is kept in the log as reading it is, once for each transcript the page has
/// lines of; neither the query nor the lines are. Each of these [`TranscriptAccessed`] is one more statement where the
/// application writes its log, at most one for each of the [`TRANSCRIPT_HITS_PER_PAGE`] lines.
///
/// `viewer` may read the transcripts of the scheduled meetings they host, or of all they take part in when they
/// [moderate](MeetingAbility::Moderate), and those they were in the room for while they still take part in the
/// meeting; of every meeting when they [manage recordings](MeetingAbility::ManageRecordings).
///
/// # Errors
///
/// - A validation error (`422`) under `query` for more than [`MAX_QUERY_CHARS`] characters.
/// - The database's error.
pub async fn search_transcripts(
    viewer: &impl MeetingAccount,
    query: &str,
    before: Option<i64>,
) -> laravel::Result<Vec<TranscriptHit>> {
    #[derive(FromRow)]
    struct HitRow {
        id: i64,
        speaker_id: i64,
        start_ms: i64,
        end_ms: i64,
        text: String,
        transcript_id: TranscriptId,
        meeting_id: MeetingId,
        started_at: Timestamp,
    }
    #[derive(FromRow)]
    struct TitleRow {
        id: MeetingId,
        title: Option<String>,
    }
    let Some(words) = words_of(Some(query))? else {
        return Ok(Vec::new());
    };
    let mut hits = db::table("meeting_transcript_lines")
        .select([
            "meeting_transcript_lines.id",
            "meeting_transcript_lines.speaker_id",
            "meeting_transcript_lines.start_ms",
            "meeting_transcript_lines.end_ms",
            "meeting_transcript_lines.text",
            "meeting_transcript_lines.transcript_id",
            "meeting_transcripts.meeting_id",
            "meeting_transcripts.started_at",
        ])
        .join(
            "meeting_transcripts",
            col("meeting_transcripts.id").eq(col("meeting_transcript_lines.transcript_id")),
        )
        .filter(finds(&words, db::default_connection()?.driver()));
    if let Some(readable) = readable_by(viewer).await? {
        hits = hits.filter(readable);
    }
    if let Some(before) = before {
        hits = hits.filter(col("meeting_transcript_lines.id").lt(before));
    }
    let rows: Vec<HitRow> = hits
        .order_by(col("meeting_transcript_lines.id").desc())
        .limit(TRANSCRIPT_HITS_PER_PAGE)
        .get()
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let speaker_ids: Vec<i64> = rows.iter().map(|row| row.speaker_id).collect();
    let speakers: Vec<Speaker> = db::table("meeting_transcript_speakers")
        .select(["id", "name"])
        .filter(col("id").is_in(speaker_ids))
        .get()
        .await?;
    let meeting_ids: Vec<MeetingId> = rows.iter().map(|row| row.meeting_id).collect();
    let titles: Vec<TitleRow> = db::table("meetings")
        .select(["id", "title"])
        .filter(col("id").is_in(meeting_ids))
        .get()
        .await?;
    let mut read: Vec<(MeetingId, TranscriptId)> = rows.iter().map(|row| (row.meeting_id, row.transcript_id)).collect();
    read.sort_unstable_by_key(|(_, transcript)| *transcript);
    read.dedup();
    for (meeting_id, transcript_id) in read {
        TranscriptAccessed {
            meeting_id,
            transcript_id,
            by: viewer.member(),
            downloaded: false,
        }
        .dispatch()
        .await?;
    }
    Ok(rows
        .into_iter()
        .map(|row| TranscriptHit {
            speaker: speakers
                .iter()
                .find(|speaker| speaker.id == row.speaker_id)
                .map_or_else(String::new, |speaker| speaker.name.clone()),
            title: titles
                .iter()
                .find(|meeting| meeting.id == row.meeting_id)
                .and_then(|meeting| meeting.title.clone()),
            transcript_id: row.transcript_id,
            meeting_id: row.meeting_id,
            started_at: row.started_at,
            line: TranscriptLine {
                id: row.id,
                speaker_id: row.speaker_id,
                start_ms: row.start_ms,
                end_ms: row.end_ms,
                text: row.text,
            },
        })
        .collect())
}

/// The condition that `viewer` may read a transcript: of the scheduled meetings they host, or of all they take part in
/// when they
/// [moderate](MeetingAbility::Moderate), and those they were in the room for while they still take part in its
/// meeting, as for its recordings; none when they [manage recordings](MeetingAbility::ManageRecordings), who read
/// every one.
async fn readable_by(viewer: &impl MeetingAccount) -> laravel::Result<Option<Condition>> {
    if viewer.may(MeetingAbility::ManageRecordings).await? {
        return Ok(None);
    }
    let (kind, member_id) = columns_of(viewer.member())?;
    let taking_part = db::table("meeting_participants")
        .select(["meeting_id"])
        .filter(col("member_kind").eq(kind))
        .filter(col("member_id").eq(member_id));
    let mut hosted = taking_part.clone();
    if !viewer.may(MeetingAbility::Moderate).await? {
        let scheduled = db::table("meetings")
            .select(["id"])
            .filter(col("kind").eq(MeetingKind::Scheduled));
        hosted = hosted
            .filter(col("role").eq(Role::Host))
            .filter(col("meeting_id").is_in(scheduled));
    }
    Ok(Some(
        col("meeting_transcripts.meeting_id").is_in(hosted)
            | (col("meeting_transcripts.meeting_id").is_in(taking_part)
                & col("meeting_transcripts.id").is_in(read_by(viewer.member())?)),
    ))
}

/// How many transcripts [`all_transcripts`] lists at once.
pub const TRANSCRIPTS_PER_PAGE: u64 = 50;

/// A page of the transcripts of every meeting `viewer` may read, the newest first, before the transcript `before` if
/// given: as [`search_transcripts`] says who may read which.
///
/// # Errors
///
/// The database's error.
pub async fn all_transcripts(
    viewer: &impl MeetingAccount,
    before: Option<TranscriptId>,
) -> laravel::Result<Vec<Transcript>> {
    let mut query = db::table("meeting_transcripts");
    if let Some(readable) = readable_by(viewer).await? {
        query = query.filter(readable);
    }
    if let Some(before) = before {
        query = query.filter(col("meeting_transcripts.id").lt(before));
    }
    let rows: Vec<TranscriptRow> = query
        .order_by(col("meeting_transcripts.id").desc())
        .limit(TRANSCRIPTS_PER_PAGE)
        .get()
        .await?;
    // Who may delete each is the page of its meeting's to say.
    described(rows, Reach::Heard(viewer.member())).await
}

/// Deletes the transcript `transcript` of the meeting `id` with all its lines, as `by`.
///
/// # Errors
///
/// - `404` when the meeting or the transcript isn't there, or `by` may not read it.
/// - [`Refused`](crate::Refused) (`403`) when `by` may read it but neither hosts the scheduled meeting, or started the
///   recording of the call or the huddle, nor [manages recordings](MeetingAbility::ManageRecordings).
/// - [`NotNow`](crate::NotNow) (`409`) while its recording runs.
/// - The database's error.
pub async fn delete_transcript(
    id: MeetingId,
    transcript: TranscriptId,
    by: &impl MeetingAccount,
) -> laravel::Result<()> {
    let reach = reach(id, by).await?;
    let by = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let row = readable_row(id, transcript, reach).await?;
        reach.check_manages(row.started_by())?;
        if row.ended_at.is_none() {
            return Err(not_now(TRANSCRIPT_RUNNING));
        }
        delete(id, transcript, Some(by)).await
    })
    .await
}

/// Deletes the transcript `transcript` of the meeting `id`, whose row the caller locked, with its lines; `by` is who
/// did, nobody when its time was up.
pub(crate) async fn delete(id: MeetingId, transcript: TranscriptId, by: Option<Member>) -> laravel::Result<()> {
    let recording: Option<Option<RecordingId>> = db::table("meeting_transcripts")
        .filter(col("id").eq(transcript))
        .value("recording_id")
        .await?;
    // Children first: MySQL and MariaDB check a cascade per row.
    db::table("meeting_transcript_lines")
        .filter(col("transcript_id").eq(transcript))
        .delete()
        .await?;
    db::table("meeting_transcript_speakers")
        .filter(col("transcript_id").eq(transcript))
        .delete()
        .await?;
    db::table("meeting_transcript_readers")
        .filter(col("transcript_id").eq(transcript))
        .delete()
        .await?;
    let deleted = db::table("meeting_transcripts")
        .filter(col("id").eq(transcript))
        .delete()
        .await?;
    if let Some(recording) = recording.flatten() {
        crate::transcribing::forget_waiting(id, recording).await?;
    }
    if deleted > 0 {
        TranscriptDeleted {
            meeting_id: id,
            transcript_id: transcript,
            by,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

#[derive(FromRow)]
struct DueTranscript {
    id: TranscriptId,
    meeting_id: MeetingId,
}

/// How many transcripts the daily prune deletes per query.
const PRUNED_AT_ONCE: u64 = 100;

/// Deletes every transcript whose time is up, once a day, with all its lines.
///
/// The time of one of a meeting that is over and that nobody takes part in any more is up at once.
///
/// The consents and their history stay, as the proof of what was written down and why.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct PruneTranscripts;

#[job(name = "meetings.prune_transcripts", tries = 3, backoff = [1.minutes(), 10.minutes()])]
impl PruneTranscripts {
    async fn handle(self, retention: Inject<TranscriptRetention>) -> laravel::Result<()> {
        // In hours: a timestamp has no calendar days.
        let due = now()? - (i64::from(retention.0.get()) * 24).hours();
        loop {
            let transcripts: Vec<DueTranscript> = db::table("meeting_transcripts")
                .select(["id", "meeting_id"])
                .filter(col("ended_at").is_not_null())
                .filter(col("ended_at").lt(due) | col("meeting_id").is_in(abandoned()))
                .order_by(col("id").asc())
                .limit(PRUNED_AT_ONCE)
                .get()
                .await?;
            if transcripts.is_empty() {
                return Ok(());
            }
            for DueTranscript { id, meeting_id } in transcripts {
                db::transaction_with_attempts(ATTEMPTS, async move |_| {
                    // Another prune may have taken the meeting since the list was read: nothing is left to delete.
                    if locked_if_there(meeting_id).await?.is_none() {
                        return Ok(());
                    }
                    delete(meeting_id, id, None).await
                })
                .await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_as_hours_minutes_and_seconds() {
        assert_eq!(clock(0), "00:00:00");
        assert_eq!(clock(192_999), "00:03:12");
        assert_eq!(clock(3_723_000), "01:02:03");
        assert_eq!(clock(-5), "00:00:00");
    }
}
