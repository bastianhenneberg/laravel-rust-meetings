//! Writing down what a recording says: once a track is kept, a queued job hands its sound to the application's
//! speech-to-text service, such as a Whisper server of its own, and keeps what it hears as lines of the meeting's
//! transcript, each at its time from the start of the recording, under the name of whoever said it.
//!
//! The sound is decrypted into memory only, never onto a disk. What is heard is kept in blocks as it comes: a run that
//! breaks off, such as on a deploy, goes on where the last block ended. Every block is written under the meeting's
//! lock and only while the track still waits for it, so that a consent withdrawn meanwhile ends the run without
//! another line, and two runs never write the same line twice.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use laravel::Enum;
use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow, col, values};
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use laravel::stream::{BoxStream, StreamExt};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::MeetingId;
use crate::events::TranscriptPartFailed;
use crate::locking::{ATTEMPTS, locked_if_there, now};
use crate::media::Media;
use crate::recordings::{RecordingId, TrackState};
use crate::sealing::{Damaged, FileKey, Sealed};
use crate::storing::StoreRecordings;
use crate::transcripts::{self, MAX_LINE_CHARS, TranscriptId};

/// A speech-to-text service the application runs, such as a Whisper server of its own, which writes down a track.
///
/// Give it to the package with
/// [`MeetingsServiceProvider::transcribe_with`](crate::MeetingsServiceProvider::transcribe_with); without one, no
/// recording asks for a transcript.
///
/// It runs in the queued job [`TranscribeTrack`] on the queue `transcripts`, which a worker of its own reads: a
/// track of an hour takes long, and nothing else waits for it. Each track is handed over whole, its sound in memory;
/// what is heard comes back as a stream of [`Segment`]s, kept in blocks as they come.
///
/// ```ignore
/// use laravel_rust_meetings::{Segments, Transcriber, TranscriberError, TranscriptionRequest};
///
/// struct Whisper;
///
/// impl Transcriber for Whisper {
///     async fn transcribe(&self, request: TranscriptionRequest) -> Result<Segments, TranscriberError> {
///         // Send request.sound to the service, and stream what it hears.
///     }
/// }
/// ```
pub trait Transcriber: Send + Sync + 'static {
    /// What the sound of `request` says, from [`TranscriptionRequest::from`] on, as segments in the order they are
    /// said.
    ///
    /// # Errors
    ///
    /// [`TranscriberError::Busy`] while the service is busy with another track, [`TranscriberError::Unreadable`] for
    /// sound it can't read, and [`TranscriberError::Failed`] for anything else, such as a service that can't be
    /// reached.
    /// The stream answers the same errors for what goes wrong while it runs.
    fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> impl Future<Output = Result<Segments, TranscriberError>> + Send;
}

/// What a [`Transcriber`] hears, segment by segment, in the order the segments are said.
pub type Segments = BoxStream<'static, Result<Segment, TranscriberError>>;

/// A language a [`Transcriber`] may hear, as BCP 47 names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Language {
    /// German, `de`.
    German,
    /// English, `en`.
    English,
}

impl Language {
    /// Its code, as BCP 47 names it: `de`, `en`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::German => "de",
            Self::English => "en",
        }
    }
}

/// One track for a [`Transcriber`] to write down.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TranscriptionRequest {
    /// The sound of one attendee, `audio/ogg` with Opus, as the media server recorded it.
    pub sound: Vec<u8>,
    /// The languages that may be spoken in it: the service picks the likeliest of them for the whole track.
    pub languages: Vec<Language>,
    /// Words the service is to listen out for: always empty, as the package no longer looks them up for each track.
    #[deprecated(since = "0.6.1", note = "always empty; it goes in 0.7")]
    pub words: Vec<String>,
    /// How far it was written down before: the service starts there, and still counts each segment from the start of
    /// the track.
    pub from: Duration,
}

impl TranscriptionRequest {
    /// The track `sound`, in one of `languages`, with `words` to listen out for, to be written down from `from` on;
    /// for an application's tests of its own [`Transcriber`].
    #[must_use]
    #[expect(deprecated, reason = "keeps the words its caller gives until the field goes in 0.7")]
    pub const fn new(sound: Vec<u8>, languages: Vec<Language>, words: Vec<String>, from: Duration) -> Self {
        Self {
            sound,
            languages,
            words,
            from,
        }
    }
}

impl fmt::Debug for TranscriptionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscriptionRequest")
            .field("sound", &self.sound.len())
            .field("languages", &self.languages)
            .field("from", &self.from)
            .finish_non_exhaustive()
    }
}

/// A part of a track a [`Transcriber`] heard: its words, from when to when, counted from the start of the track.
#[derive(Clone, PartialEq, Eq)]
pub struct Segment {
    start: Duration,
    end: Duration,
    text: String,
}

impl Segment {
    /// The words `text`, said from `start` to `end`; their spaces around are dropped.
    ///
    /// # Errors
    ///
    /// When `end` comes before `start`.
    pub fn new(start: Duration, end: Duration, text: &str) -> laravel::Result<Self> {
        if end < start {
            return Err(laravel::Error::msg("a segment ends before it starts"));
        }
        Ok(Self {
            start,
            end,
            text: text.trim().to_owned(),
        })
    }

    /// When it starts, from the start of the track.
    #[must_use]
    pub const fn start(&self) -> Duration {
        self.start
    }

    /// When it ends.
    #[must_use]
    pub const fn end(&self) -> Duration {
        self.end
    }

    /// Its words.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Debug for Segment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Segment")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("text", &self.text.chars().count())
            .finish()
    }
}

/// Why a [`Transcriber`] didn't write a track down.
#[derive(Debug)]
#[non_exhaustive]
pub enum TranscriberError {
    /// The service is busy, such as with another track or while it loads its model: the job asks again after
    /// `retry_after`, and it doesn't count as a failure.
    Busy {
        /// How long to wait.
        retry_after: Duration,
    },
    /// The sound can't be read: asking again won't help, and the transcript misses this part.
    Unreadable(String),
    /// Anything else, such as a service that can't be reached: the job tries again later, five times at most.
    Failed(laravel::Error),
}

impl fmt::Display for TranscriberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy { retry_after } => write!(f, "the transcriber is busy for {}s", retry_after.as_secs()),
            Self::Unreadable(reason) => write!(f, "the transcriber can't read the sound: {reason}"),
            Self::Failed(error) => write!(f, "the transcriber failed: {error}"),
        }
    }
}

impl From<laravel::Error> for TranscriberError {
    fn from(error: laravel::Error) -> Self {
        Self::Failed(error)
    }
}

/// What a [`Transcriber`] answers, boxed so that the container can hold any of them.
type Answer<'a> = Pin<Box<dyn Future<Output = Result<Segments, TranscriberError>> + Send + 'a>>;

/// [`Transcriber`] as a trait object.
trait AnyTranscriber: Send + Sync {
    fn transcribe(&self, request: TranscriptionRequest) -> Answer<'_>;
}

impl<T: Transcriber> AnyTranscriber for T {
    fn transcribe(&self, request: TranscriptionRequest) -> Answer<'_> {
        Box::pin(Transcriber::transcribe(self, request))
    }
}

/// The application's [`Transcriber`], if it gave one, as the container holds it.
#[derive(Clone, Default)]
pub(crate) struct Transcription(Option<Arc<dyn AnyTranscriber>>);

impl fmt::Debug for Transcription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Transcription(on)"
        } else {
            "Transcription(off)"
        })
    }
}

impl Transcription {
    pub(crate) fn by(transcriber: impl Transcriber) -> Self {
        Self(Some(Arc::new(transcriber)))
    }
}

/// Whether the application gave the package a [`Transcriber`].
pub(crate) async fn is_set_up() -> laravel::Result<bool> {
    Ok(laravel::resolve::<Transcription>().await?.0.is_some())
}

/// Where the transcript of a track stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TranscriptState {
    /// It is to be written down, once the track is kept.
    Pending,
    /// It is written down, or its transcript was deleted before.
    Done,
    /// It couldn't be: the track's file broke off, was lost, or couldn't be read.
    Failed,
    /// Its attendee withdrew their consent to the transcript.
    Withdrawn,
}

/// The languages a meeting is written down in.
const LANGUAGES: [Language; 2] = [Language::German, Language::English];

/// How many segments are kept at once.
const SEGMENTS_PER_BLOCK: usize = 20;

/// How long segments wait at most before they are kept: a run that breaks off loses no more.
const BLOCK_SECONDS: u64 = 30;

/// How long one run may take: a track lasts four hours at most, and a service on two cores writes that down in three.
pub(crate) const RUN_HOURS: i64 = 5;

/// Writes down one kept track of an attendee who consented to a transcript.
///
/// The package dispatches it once the track is kept, and the sweep when it waits longer than a run may take; an
/// application runs it on a worker for the queue `transcripts`. Each track has a job of its own: one that keeps
/// failing uses up its own tries, and the others are written down all the same.
#[derive(Clone, Debug, Queueable)]
pub struct TranscribeTrack {
    track_id: i64,
}

impl TranscribeTrack {
    /// The job for the track `track_id`, the key of its row in `meeting_recording_tracks`.
    #[must_use]
    pub const fn of(track_id: i64) -> Self {
        Self { track_id }
    }

    /// The track it writes down.
    #[must_use]
    pub const fn track_id(&self) -> i64 {
        self.track_id
    }
}

#[job(
    name = "meetings.transcribe_track",
    queue = "transcripts",
    retry_for = 48.hours(),
    max_errors = 5,
    backoff = [1.minutes(), 10.minutes(), 1.hours()],
    timeout = 5.hours()
)]
impl TranscribeTrack {
    async fn handle(
        self,
        attempt: &Attempt,
        media: Inject<Media>,
        transcription: Inject<Transcription>,
    ) -> laravel::Result<()> {
        let (Some(transcriber), Some(store)) = (transcription.0.clone(), media.store()) else {
            return Ok(());
        };
        let Some(track) = waiting(self.track_id).await? else {
            return Ok(());
        };
        let path = store.store_path(&track.sealed_file)?;
        match write_down(&track, path, transcriber.as_ref()).await {
            Ok(()) => Ok(()),
            Err(TranscriberError::Busy { retry_after }) => {
                attempt.release(retry_after);
                Ok(())
            }
            Err(TranscriberError::Unreadable(reason)) => {
                laravel::report(laravel::Error::msg(format!("a track can't be written down: {reason}")));
                give_up(track.meeting_id, track.id).await
            }
            // Another try reads the same broken seal: the transcript misses the track at once.
            Err(TranscriberError::Failed(error)) if error.is::<Damaged>() => {
                laravel::report(error);
                give_up(track.meeting_id, track.id).await
            }
            Err(TranscriberError::Failed(error)) => Err(error),
        }
    }

    /// Gives up the track: the transcript misses it.
    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        match waiting(self.track_id).await? {
            Some(track) => give_up(track.meeting_id, track.id).await,
            None => Ok(()),
        }
    }
}

#[derive(FromRow)]
struct WaitingTrack {
    id: i64,
    meeting_id: MeetingId,
    recording_id: RecordingId,
    transcript_consent_id: i64,
    sealed_file: String,
    key: Encrypted<String>,
    started_at: Option<Timestamp>,
    transcribed_until_ms: i64,
}

/// The track `track_id`, while it is kept and waits to be written down.
async fn waiting(track_id: i64) -> laravel::Result<Option<WaitingTrack>> {
    db::table("meeting_recording_tracks")
        .select([
            "meeting_recording_tracks.id",
            "meeting_recordings.meeting_id",
            "meeting_recording_tracks.recording_id",
            "meeting_recording_tracks.transcript_consent_id",
            "meeting_recording_tracks.sealed_file",
            "meeting_recording_tracks.key",
            "meeting_recording_tracks.started_at",
            "meeting_recording_tracks.transcribed_until_ms",
        ])
        .join(
            "meeting_recordings",
            col("meeting_recordings.id").eq(col("meeting_recording_tracks.recording_id")),
        )
        .filter(col("meeting_recording_tracks.id").eq(track_id))
        .filter(col("meeting_recording_tracks.state").eq(TrackState::Stored))
        .filter(col("meeting_recording_tracks.transcript_state").eq(TranscriptState::Pending))
        .first()
        .await
}

/// Where the lines of one track go.
struct Writing {
    transcript_id: TranscriptId,
    speaker_id: i64,
    /// When the track started, from the start of the recording.
    offset_ms: i64,
}

/// Writes down `track`, whose sound is sealed at `path`.
async fn write_down(
    track: &WaitingTrack,
    path: std::path::PathBuf,
    transcriber: &dyn AnyTranscriber,
) -> Result<(), TranscriberError> {
    let id = track.meeting_id;
    let Some(writing) = take_on(id, track).await? else {
        return Ok(());
    };
    let key = track.key.as_str().to_owned();
    let sound = laravel::task::spawn_blocking(move || Sealed::open(&path, &FileKey::from_text(&key)?)?.read_all())
        .await
        .map_err(laravel::Error::from)??;
    let mut until = track.transcribed_until_ms;
    let request = TranscriptionRequest::new(
        sound,
        LANGUAGES.to_vec(),
        Vec::new(),
        Duration::from_millis(u64::try_from(until).unwrap_or(0)),
    );
    let mut segments = transcriber.transcribe(request).await?;
    let mut block = Vec::new();
    let mut since = Instant::now();
    while let Some(segment) = segments.next().await {
        block.push(segment?);
        if block.len() >= SEGMENTS_PER_BLOCK || since.elapsed() >= Duration::from_secs(BLOCK_SECONDS) {
            match keep(id, track.id, &writing, until, std::mem::take(&mut block)).await? {
                Some(kept) => until = kept,
                // Withdrawn, given up or written by another run meanwhile: this one stops.
                None => return Ok(()),
            }
            since = Instant::now();
        }
    }
    if keep(id, track.id, &writing, until, block).await?.is_some() {
        written(id, track.id, track.recording_id).await?;
    }
    Ok(())
}

/// Takes on `track` of the meeting `id`, while it still waits to be written down and its attendee still consents:
/// where its lines go, under the name the attendee has now. Nothing to write when its transcript was deleted, and
/// nothing to do when it doesn't wait any more.
async fn take_on(id: MeetingId, track: &WaitingTrack) -> laravel::Result<Option<Writing>> {
    let Some(attendee) = crate::consents::attendee_of(track.transcript_consent_id).await? else {
        return Ok(None);
    };
    let name = transcripts::name_of(id, attendee).await?;
    let (track_id, recording_id, consent_id) = (track.id, track.recording_id, track.transcript_consent_id);
    let started_at = track.started_at;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        if locked_if_there(id).await?.is_none() || !still_pending(track_id).await? {
            return Ok(None);
        }
        if !crate::consents::is_given(consent_id).await? {
            return Ok(None);
        }
        let Some(transcript) = transcripts::of_recording(recording_id).await? else {
            // Deleted while its recording was written down: nothing is kept of it any more.
            finish(id, track_id, recording_id).await?;
            return Ok(None);
        };
        let speaker_id = transcripts::speaker(transcript.id, attendee, &name).await?;
        db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .update(values! { transcribing_since: now()? })
            .await?;
        Ok(Some(Writing {
            transcript_id: transcript.id,
            speaker_id,
            offset_ms: started_at.map_or(0, |at| at.as_millisecond() - transcript.started_at.as_millisecond()),
        }))
    })
    .await
}

async fn still_pending(track: i64) -> laravel::Result<bool> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .exists()
        .await
}

/// Keeps `segments` of the track `track_id` as lines, those from `until` on, while it waits to be written down and was
/// written down to `until`; answers how far it is written down now, or nothing when another change came first.
async fn keep(
    id: MeetingId,
    track_id: i64,
    writing: &Writing,
    until: i64,
    segments: Vec<Segment>,
) -> laravel::Result<Option<i64>> {
    let (transcript_id, speaker_id, offset_ms) = (writing.transcript_id, writing.speaker_id, writing.offset_ms);
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        if locked_if_there(id).await?.is_none() {
            return Ok(None);
        }
        let current: Option<i64> = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .filter(col("transcript_state").eq(TranscriptState::Pending))
            .value("transcribed_until_ms")
            .await?;
        if current != Some(until) {
            return Ok(None);
        }
        let mut reached = until;
        let mut lines = Vec::new();
        for segment in &segments {
            let (start, end) = (millis(segment.start), millis(segment.end));
            if start < until {
                continue;
            }
            reached = reached.max(end);
            let text: String = segment.text.chars().take(MAX_LINE_CHARS).collect();
            if text.is_empty() {
                continue;
            }
            lines.push(values! {
                transcript_id: transcript_id,
                speaker_id: speaker_id,
                start_ms: offset_ms + start,
                end_ms: offset_ms + end,
                text: text,
            });
        }
        if !lines.is_empty() {
            db::table("meeting_transcript_lines").insert(lines).await?;
        }
        db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .update(values! { transcribed_until_ms: reached })
            .await?;
        Ok(Some(reached))
    })
    .await
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// Keeps that the track `track_id` is written down to its end.
async fn written(id: MeetingId, track_id: i64, recording: RecordingId) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        if locked_if_there(id).await?.is_none() {
            return Ok(());
        }
        finish(id, track_id, recording).await
    })
    .await
}

/// Marks the track `track_id` of the meeting `id`, whose row the caller locked, as written down, when it still waits:
/// its sound goes, unless it is kept to be listened to.
async fn finish(id: MeetingId, track_id: i64, recording: RecordingId) -> laravel::Result<()> {
    let changed = db::table("meeting_recording_tracks")
        .filter(col("id").eq(track_id))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .update(values! { transcript_state: TranscriptState::Done, transcribing_since: None::<Timestamp> })
        .await?;
    if changed > 0 {
        StoreRecordings::of(id).dispatch().await?;
        transcripts::settle(id, recording).await?;
    }
    Ok(())
}

/// Stops waiting for the tracks of `recording` in the meeting `id`, whose row the caller locked, to be written down,
/// now that its transcript is deleted: a run under way stops before its next block, and the sound of a track recorded
/// for the transcript alone goes at once.
pub(crate) async fn forget_waiting(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    let changed = db::table("meeting_recording_tracks")
        .filter(col("recording_id").eq(recording))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .update(values! { transcript_state: TranscriptState::Done, transcribing_since: None::<Timestamp> })
        .await?;
    if changed > 0 {
        StoreRecordings::of(id).dispatch().await?;
    }
    Ok(())
}

/// Lets the track `track_id` of `recording`, given up before its sound was there, wait to be written down again, now
/// that it was recorded after all, while its transcript is still there: that transcript isn't ready until it is
/// written down. `missing` when it was given up as a part the transcript misses, which it doesn't any more.
pub(crate) async fn wait_again(track_id: i64, recording: RecordingId, missing: bool) -> laravel::Result<()> {
    let Some(transcript) = transcripts::of_recording(recording).await? else {
        return Ok(());
    };
    let changed = db::table("meeting_recording_tracks")
        .filter(col("id").eq(track_id))
        .filter(col("transcript_state").eq(TranscriptState::Failed))
        .update(values! { transcript_state: TranscriptState::Pending })
        .await?;
    if changed == 0 {
        return Ok(());
    }
    if missing {
        db::table("meeting_transcripts")
            .filter(col("id").eq(transcript.id))
            .update(values! { missing_parts: transcript.missing_parts.saturating_sub(1).max(0) })
            .await?;
    }
    transcripts::unsettle(recording).await
}

/// Gives up writing down the track `track_id` of the meeting `id`.
async fn give_up(id: MeetingId, track_id: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        if locked_if_there(id).await?.is_none() {
            return Ok(());
        }
        let recording: Option<RecordingId> = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .value("recording_id")
            .await?;
        match recording {
            Some(recording) => not_transcribed(id, track_id, recording, true).await,
            None => Ok(()),
        }
    })
    .await
}

/// Keeps that the track `track_id` of `recording` in the meeting `id`, whose row the caller locked, won't be written
/// down, when it still waits to be; `missing` when something was recorded that the transcript now misses. A track
/// recorded for the transcript alone is deleted.
pub(crate) async fn not_transcribed(
    id: MeetingId,
    track_id: i64,
    recording: RecordingId,
    missing: bool,
) -> laravel::Result<()> {
    let changed = db::table("meeting_recording_tracks")
        .filter(col("id").eq(track_id))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .update(values! { transcript_state: TranscriptState::Failed, transcribing_since: None::<Timestamp> })
        .await?;
    if changed == 0 {
        return Ok(());
    }
    if missing && let Some(transcript) = transcripts::of_recording(recording).await? {
        db::table("meeting_transcripts")
            .filter(col("id").eq(transcript.id))
            .update(values! { missing_parts: transcript.missing_parts.saturating_add(1) })
            .await?;
        let consent: Option<i64> = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .value("transcript_consent_id")
            .await?;
        if let Some(attendee) = match consent {
            Some(consent) => crate::consents::attendee_of(consent).await?,
            None => None,
        } {
            TranscriptPartFailed {
                meeting_id: id,
                transcript_id: transcript.id,
                attendee,
            }
            .dispatch()
            .await?;
        }
    }
    StoreRecordings::of(id).dispatch().await?;
    transcripts::settle(id, recording).await
}

/// Queues writing down the track `track_id`, which waits for it, and keeps when: the sweep queues it again only once a
/// run may have broken off.
pub(crate) async fn queue(track_id: i64) -> laravel::Result<()> {
    if !is_set_up().await? {
        return Ok(());
    }
    let queued = db::table("meeting_recording_tracks")
        .filter(col("id").eq(track_id))
        .filter(col("state").eq(TrackState::Stored))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .filter(col("transcribing_since").is_null() | col("transcribing_since").lt(lost()?))
        .update(values! { transcribing_since: now()? })
        .await?;
    if queued == 0 {
        return Ok(());
    }
    TranscribeTrack::of(track_id).dispatch().await.map(drop)
}

/// The kept tracks that wait to be written down, and that no run took on or queued within the time a run may take:
/// lost to a crash, or never queued.
pub(crate) async fn tracks_left_waiting() -> laravel::Result<Vec<i64>> {
    db::table("meeting_recording_tracks")
        .filter(col("state").eq(TrackState::Stored))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .filter(col("transcribing_since").is_null() | col("transcribing_since").lt(lost()?))
        .order_by(col("id").asc())
        .pluck("id")
        .await
}

/// Before when a run that took a track on must have broken off.
fn lost() -> laravel::Result<Timestamp> {
    Ok(now()? - (RUN_HOURS + 1).hours())
}
