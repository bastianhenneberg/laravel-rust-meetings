//! Recording a meeting: a host starts and stops it, in a call or a huddle whoever may record, and the sound of each
//! attendee who consented is recorded on a track of its own.
//!
//! What should be recorded is in the database; the media server does the recording. One job, [`SyncRecording`], brings
//! the second in line with the first, after every change and every few minutes: it stops what is recorded without a
//! consent or a running recording, whatever else fails, shows everyone in the room that the meeting is recorded, and
//! only then starts what is missing. It may run twice at once, late, or again after a failure, and ends with the same
//! result.

use laravel::Enum;
use laravel::Newtype;
use laravel::cache;
use laravel::console::{Console, command};
use laravel::db::{self, FromRow, col, values};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::{Deserialize, Serialize};

use crate::attending::{hosting, hosts_of, members_of, participant};
use crate::consents::{answers_in, consenting};
use crate::events::{
    RecordingEnded, RecordingResumed, RecordingStarted, RecordingUnavailable, TrackRecordingEnded,
    TrackRecordingStarted,
};
use crate::locking::{ATTEMPTS, locked, now, still_running};
use crate::media::{Capture, CaptureId, CaptureState, Media, Microphone, Recorded, RoomName, RoomNotice};
use crate::messages::{
    CONVERSATION_NOT_RECORDED, MEETING_NOT_STARTED, NOT_IN_THE_ROOM, ONLY_WHO_RECORDS, RECORDING_NOT_ALLOWED,
    RECORDING_NOT_SET_UP, TRANSCRIPTS_NOT_SET_UP,
};
use crate::refused::{already_recorded, not_now, refused};
use crate::rows::{MeetingRow, MemberKind, ParticipantRow, columns_of, is_member, member_from};
use crate::storing::{StoreRecordings, TRACK_TOKEN, meetings_with_late_files, to_forget};
use crate::transcribing::{self, TranscriptState};
use crate::transcripts;
use crate::{Attendee, ConsentKind, Consented, MeetingAbility, MeetingAccount, MeetingId, MeetingKind, Role};

/// The key of a recording of a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
#[serde(transparent)]
pub struct RecordingId(i64);

impl RecordingId {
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

/// Whether a meeting is still recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRecordingState"))]
pub enum RecordingState {
    /// It is recorded now.
    Running,
    /// It isn't any more.
    Ended,
}

/// What a host asks everyone in the room for when they start recording: each attendee consents to it, or doesn't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRecords"))]
pub enum Records {
    /// Their sound, to listen to later.
    #[default]
    Sound,
    /// A transcript of what they say, written down by the application's [`Transcriber`](crate::Transcriber) once the
    /// recording stopped; their sound is deleted as soon as it is.
    Transcript,
    /// Both, each with a consent of its own.
    SoundAndTranscript,
}

impl Records {
    /// Whether attendees are asked to consent to `kind`.
    #[must_use]
    pub const fn asks(self, kind: ConsentKind) -> bool {
        match kind {
            ConsentKind::Recording => matches!(self, Self::Sound | Self::SoundAndTranscript),
            ConsentKind::Transcript => matches!(self, Self::Transcript | Self::SoundAndTranscript),
        }
    }

    const fn from_columns(sound: bool, transcript: bool) -> Self {
        match (sound, transcript) {
            (true, true) => Self::SoundAndTranscript,
            (false, true) => Self::Transcript,
            _ => Self::Sound,
        }
    }
}

/// A recording of a meeting, from when someone started it until it stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRecording"))]
pub struct Recording {
    /// The recording's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: RecordingId,
    /// Whether it still runs.
    pub state: RecordingState,
    /// What it asks everyone for.
    pub records: Records,
    /// Who started it.
    pub started_by: Member,
    /// When.
    #[cfg_attr(feature = "typescript", ts(type = "string"))]
    pub started_at: Timestamp,
    /// When it stopped.
    #[cfg_attr(feature = "typescript", ts(type = "string | null"))]
    pub ended_at: Option<Timestamp>,
}

#[derive(FromRow)]
struct RecordingRow {
    id: RecordingId,
    state: RecordingState,
    asks_sound: bool,
    asks_transcript: bool,
    started_by_kind: MemberKind,
    started_by_id: i64,
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
    unavailable_since: Option<Timestamp>,
}

impl RecordingRow {
    const fn records(&self) -> Records {
        Records::from_columns(self.asks_sound, self.asks_transcript)
    }

    const fn into_recording(self) -> Recording {
        Recording {
            id: self.id,
            state: self.state,
            records: self.records(),
            started_by: member_from(self.started_by_kind, self.started_by_id),
            started_at: self.started_at,
            ended_at: self.ended_at,
        }
    }
}

/// Where the recording of one attendee's track stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TrackState {
    /// The media server is being asked for it.
    Starting,
    /// The media server refused it or couldn't be reached, and is asked again later.
    Waiting,
    /// The media server records it.
    Recording,
    /// It is over, and its file waits to be kept.
    Ended,
    /// Its file is kept, encrypted.
    Stored,
    /// The media server broke it off.
    Failed,
    /// Its file never came from the media server, came empty, or holds no sound that can be read.
    Lost,
    /// Stopped here before the media server wrote any of it: nothing to keep, nothing missing.
    Empty,
}

impl TrackState {
    pub(crate) const OPEN: [Self; 3] = [Self::Starting, Self::Waiting, Self::Recording];
    /// Closed for good: kept, or nothing left to keep.
    pub(crate) const CLOSED: [Self; 4] = [Self::Stored, Self::Failed, Self::Lost, Self::Empty];
}

#[derive(FromRow)]
struct TrackRow {
    id: i64,
    recording_id: RecordingId,
    consent_id: i64,
    transcript_consent_id: Option<i64>,
    keeps_sound: bool,
    transcript_state: Option<TranscriptState>,
    state: TrackState,
    media_track_id: String,
    capture_id: Option<String>,
    file: String,
    attempts: i32,
    retry_at: Option<Timestamp>,
    requested_at: Option<Timestamp>,
    created_at: Timestamp,
    started_at: Option<Timestamp>,
    stopped_at: Option<Timestamp>,
    ended_at: Option<Timestamp>,
    withdrawn_at: Option<Timestamp>,
}

impl TrackRow {
    /// Whether `capture` is the recording of this track: the one it is kept with, or while it waits for one, any of its
    /// track that isn't `kept` with another.
    fn is_of(&self, capture: &Capture, kept: &[String]) -> bool {
        let id = capture.id.as_str();
        self.media_track_id == capture.track.as_str()
            && match self.capture_id.as_deref() {
                Some(own) => own == id,
                None => !kept.iter().any(|kept| kept == id),
            }
    }

    /// Whether it records what `consent` consents to now, no more and no less: a track whose consents changed is
    /// stopped, and another one records what they consent to from then on.
    fn records_for(&self, consent: &Consented) -> bool {
        self.consent_id == consent.consent_id()
            && self.keeps_sound == consent.keeps_sound()
            && self.transcript_consent_id == consent.transcript_consent_id()
    }

    /// Whether the recording `running` still wants it, given who consents: neither withdrawn nor replaced by a track
    /// of another consent, such as one of sound and transcript where it kept the sound alone.
    fn wanted_by(&self, running: Option<RecordingId>, consents: &[Consented]) -> bool {
        running == Some(self.recording_id)
            && self.withdrawn_at.is_none()
            && consents.iter().any(|consent| self.records_for(consent))
    }

    /// Whether the media server took it on and broke it off after `then`.
    fn broke_off_after(&self, then: Timestamp) -> bool {
        self.state == TrackState::Failed && self.capture_id.is_some() && self.ended_at.is_some_and(|ended| ended > then)
    }

    /// Whether it was recorded for less than a second until it was to stop, or ended, or until `now` while it is open:
    /// too short for the media server to have written anything. One whose answer never came counts from its request.
    fn ran_too_short_to_hear(&self, now: Timestamp) -> bool {
        // A busy media server takes longer than that to answer the stop alone.
        let ended = self.stopped_at.or(self.ended_at).unwrap_or(now);
        self.started_at
            .or(self.requested_at)
            .is_some_and(|started| ended.as_millisecond() - started.as_millisecond() < UNHEARD_UNDER_MS)
    }

    /// When it was asked to stop, now that the media server still records it: never while it is wanted, and anew
    /// once the media server records it longer after the last request than it takes to stop a track, as when that
    /// request failed.
    fn stop_asked_at(&self, still_wanted: bool, now: Timestamp) -> Option<Timestamp> {
        if still_wanted {
            return None;
        }
        match self.stopped_at {
            Some(asked) if asked >= now - STOP_SECONDS.seconds() => Some(asked),
            _ => Some(now),
        }
    }

    /// Whether its request was sent before `then` and never answered.
    fn unanswered_since(&self, then: Timestamp) -> bool {
        self.state == TrackState::Starting
            && self.capture_id.is_none()
            && self.requested_at.unwrap_or(self.created_at) < then
    }
}

/// `by`'s place in `meeting`, whose recording they may start and stop: as a host, or in a call or a huddle as anyone who
/// [may record](MeetingAbility::Record). `404` when they don't take part, [`Refused`](crate::Refused) otherwise.
async fn recording_as(meeting: &MeetingRow, by: &impl MeetingAccount) -> laravel::Result<ParticipantRow> {
    if meeting.kind == MeetingKind::Scheduled {
        return hosting(meeting, by).await;
    }
    let own = participant(meeting.id, by.member()).await?.or_abort(404)?;
    if own.role == Role::Host || by.may(MeetingAbility::Record).await? || by.may(MeetingAbility::Moderate).await? {
        return Ok(own);
    }
    Err(refused(ONLY_WHO_RECORDS))
}

/// Refuses `by` unless they may start and stop the recording of the meeting `id`: what a route and a tool check before
/// they read their input.
pub(crate) async fn may_record_in(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    let meeting: MeetingRow = db::table("meetings")
        .filter(col("id").eq(id))
        .first()
        .await?
        .or_abort(404)?;
    recording_as(&meeting, by).await.map(drop)
}

/// The refusal of a recording in `meeting`, and of a consent to one: it was scheduled without, or the application
/// doesn't let calls and huddles be recorded.
pub(crate) fn not_recordable(meeting: &MeetingRow) -> laravel::Error {
    refused(match meeting.kind {
        MeetingKind::Scheduled => RECORDING_NOT_ALLOWED,
        MeetingKind::Instant | MeetingKind::Call => CONVERSATION_NOT_RECORDED,
    })
}

/// Starts recording the meeting `id`, as `by`, who hosts it, or who is in the room of a call or a huddle and
/// [may record](MeetingAbility::Record).
///
/// Everyone in the room is shown that it is recorded and asked for their consent to what `records` says, and whoever
/// gave it is recorded. One recording runs at a time.
///
/// Whether `by` may record at all, [`MeetingAbility::Record`](crate::MeetingAbility::Record), is the application's to
/// say; the routes and the tools ask it.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it, when it was scheduled without recording, or when the
///   application doesn't let [calls and huddles](crate::MeetingsServiceProvider::recording_calls_and_huddles) be
///   recorded.
/// - [`NotNow`](crate::NotNow) (`409`) before anyone joined, for a call or a huddle `by` isn't in the room of, while a
///   recording runs, saying who started it, once the meeting has ended, when the media server isn't set up to record, or
///   when a transcript is asked for and the application has no [`Transcriber`](crate::Transcriber).
/// - The database's error.
pub async fn start_recording(id: MeetingId, by: &impl MeetingAccount, records: Records) -> laravel::Result<Recording> {
    let can_record = laravel::resolve::<Media>().await?.can_record();
    let can_transcribe = transcribing::is_set_up().await?;
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        let own = recording_as(&meeting, by).await?;
        still_running(&meeting)?;
        if !meeting.allows_recording {
            return Err(not_recordable(&meeting));
        }
        if !can_record {
            return Err(not_now(RECORDING_NOT_SET_UP));
        }
        if records.asks(ConsentKind::Transcript) && !can_transcribe {
            return Err(not_now(TRANSCRIPTS_NOT_SET_UP));
        }
        if meeting.started_at.is_none() {
            return Err(not_now(MEETING_NOT_STARTED));
        }
        // Whoever records a conversation hears it, too: nobody records one from outside.
        if meeting.kind != MeetingKind::Scheduled && !own.is_present {
            return Err(not_now(NOT_IN_THE_ROOM));
        }
        if let Some(running) = running_in(id).await? {
            let starter = member_from(running.started_by_kind, running.started_by_id);
            return Err(already_recorded(
                &transcripts::name_of(id, Attendee::Member(starter)).await?,
            ));
        }
        let now = now()?;
        let (kind, member_id) = columns_of(by_member)?;
        let recording_id = RecordingId::new(
            db::table("meeting_recordings")
                .insert_get_id(
                    values! {
                        meeting_id: id,
                        state: RecordingState::Running,
                        asks_sound: records.asks(ConsentKind::Recording),
                        asks_transcript: records.asks(ConsentKind::Transcript),
                        running_key: id,
                        started_by_kind: kind,
                        started_by_id: member_id,
                        started_at: now,
                    },
                    "id",
                )
                .await?,
        );
        if records.asks(ConsentKind::Transcript) {
            transcripts::begin(id, recording_id, by_member, now).await?;
        }
        listen_all_present(id, recording_id).await?;
        RecordingStarted {
            meeting_id: id,
            recording_id,
            records,
            by: by_member,
            recipients: members_of(id).await?,
        }
        .dispatch()
        .await?;
        SyncRecording::of(id).dispatch().await?;
        Ok(Recording {
            id: recording_id,
            state: RecordingState::Running,
            records,
            started_by: by_member,
            started_at: now,
            ended_at: None,
        })
    })
    .await
}

/// Stops recording the meeting `id`, as `by`, who hosts it, or takes part in a call or a huddle and
/// [may record](MeetingAbility::Record); the meeting goes on. Stopping it again changes nothing.
///
/// Hosting is enough: whoever hosts may stop a recording they may not start.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it.
/// - The database's error.
pub async fn stop_recording(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        recording_as(&meeting, by).await?;
        end_running(id, Some(by_member)).await
    })
    .await
}

/// Ends the recording that runs in the meeting `id`, whose row the caller locked; `by` is who stopped it.
pub(crate) async fn end_running(id: MeetingId, by: Option<Member>) -> laravel::Result<()> {
    let Some(running) = running_in(id).await? else {
        return Ok(());
    };
    db::table("meeting_recordings")
        .filter(col("id").eq(running.id))
        .update(values! {
            state: RecordingState::Ended,
            running_key: None::<i64>,
            ended_at: now()?,
            unavailable_since: None::<Timestamp>,
        })
        .await?;
    RecordingEnded {
        meeting_id: id,
        recording_id: running.id,
        by,
        recipients: members_of(id).await?,
    }
    .dispatch()
    .await?;
    transcripts::end(id, running.id).await?;
    SyncRecording::of(id).dispatch().await.map(drop)
}

/// Keeps that everyone in the room of the meeting `id` now hears `recording`: they may listen to it later.
async fn listen_all_present(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    #[derive(FromRow)]
    struct Present {
        member_kind: MemberKind,
        member_id: i64,
    }
    let present: Vec<Present> = db::table("meeting_participants")
        .select(["member_kind", "member_id"])
        .filter(col("meeting_id").eq(id))
        .filter(col("is_present").eq(true))
        .get()
        .await?;
    for Present { member_kind, member_id } in present {
        listening(recording, member_kind, member_id).await?;
    }
    Ok(())
}

/// Keeps that `member` came into the room of the meeting `id`, whose row the caller locked, while it is recorded: they
/// may listen to that recording later.
pub(crate) async fn came_while_recorded(id: MeetingId, member: Member) -> laravel::Result<()> {
    let Some(running) = running_in(id).await? else {
        return Ok(());
    };
    let (kind, member_id) = columns_of(member)?;
    listening(running.id, kind, member_id).await
}

async fn listening(recording: RecordingId, kind: MemberKind, member_id: i64) -> laravel::Result<()> {
    db::table("meeting_recording_listeners")
        .insert_or_ignore(values! { recording_id: recording, member_kind: kind, member_id: member_id })
        .await?;
    transcripts::reading(recording, kind, member_id).await
}

/// Has the media server follow a change in the meeting `id`, when it is recorded now.
pub(crate) async fn sync_if_running(id: MeetingId) -> laravel::Result<()> {
    if running_in(id).await?.is_some() {
        SyncRecording::of(id).dispatch().await?;
    }
    Ok(())
}

/// Marks everything recorded with the consent `consent_id` to the recording as withdrawn at `now`: what still runs is
/// stopped, and what is kept is to be deleted. A track still to be written down keeps its sound until it is, out of
/// every mix, and is deleted then.
pub(crate) async fn withdraw_sound(consent_id: i64, now: Timestamp) -> laravel::Result<()> {
    let tracks = db::table("meeting_recording_tracks")
        .filter(col("consent_id").eq(consent_id))
        .filter(col("withdrawn_at").is_null());
    let mixed_without: Vec<RecordingId> = tracks
        .clone()
        .filter(col("keeps_sound").eq(true))
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .pluck("recording_id")
        .await?;
    tracks
        .clone()
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .update(values! { keeps_sound: false })
        .await?;
    tracks
        .filter(col("keeps_sound").eq(true))
        .update(values! { withdrawn_at: now })
        .await?;
    db::table("meeting_recordings")
        .filter(col("id").is_in(mixed_without))
        .update(values! { needs_mix: true })
        .await
        .map(drop)
}

/// Marks what was recorded in the meeting `id`, whose row the caller locked, with the consent `consent_id` to a
/// transcript as withdrawn at `now`: none of it is written down any more, and what was recorded for the transcript
/// alone is to be deleted. A transcript that waited for nothing else is ready.
pub(crate) async fn withdraw_transcript(id: MeetingId, consent_id: i64, now: Timestamp) -> laravel::Result<()> {
    let tracks = db::table("meeting_recording_tracks").filter(col("transcript_consent_id").eq(consent_id));
    let waited_for: Vec<RecordingId> = tracks
        .clone()
        .filter(col("transcript_state").eq(TranscriptState::Pending))
        .pluck("recording_id")
        .await?;
    tracks
        .clone()
        .filter(col("keeps_sound").eq(false))
        .filter(col("withdrawn_at").is_null())
        .update(values! { withdrawn_at: now })
        .await?;
    tracks
        .filter(col("transcript_state").ne(TranscriptState::Withdrawn))
        .update(values! { transcript_state: TranscriptState::Withdrawn, transcribing_since: None::<Timestamp> })
        .await?;
    for recording in waited_for {
        transcripts::settle(id, recording).await?;
    }
    Ok(())
}

/// The latest recording of the meeting `id`, running or over.
pub(crate) async fn latest_in(id: MeetingId) -> laravel::Result<Option<Recording>> {
    let row: Option<RecordingRow> = db::table("meeting_recordings")
        .filter(col("meeting_id").eq(id))
        .order_by(col("id").desc())
        .first()
        .await?;
    Ok(row.map(RecordingRow::into_recording))
}

/// What each recording of the meeting `id` that `member` was in the room for asked them: they were asked whether they
/// may be recorded, or written down, only while such a recording ran.
pub(crate) async fn asked_of(id: MeetingId, member: Member) -> laravel::Result<Vec<Records>> {
    #[derive(FromRow)]
    struct AsksRow {
        asks_sound: bool,
        asks_transcript: bool,
    }
    let listened = db::table("meeting_recording_listeners")
        .select(["recording_id"])
        .filter(is_member(member, "member")?);
    let rows: Vec<AsksRow> = db::table("meeting_recordings")
        .select(["asks_sound", "asks_transcript"])
        .filter(col("meeting_id").eq(id))
        .filter(col("id").is_in(listened))
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| Records::from_columns(row.asks_sound, row.asks_transcript))
        .collect())
}

async fn running_in(id: MeetingId) -> laravel::Result<Option<RecordingRow>> {
    db::table("meeting_recordings")
        .filter(col("running_key").eq(id))
        .first()
        .await
}

/// The tracks of the meeting `id` that are recorded now or about to be, withdrawn ones included until they stopped.
async fn open_tracks(id: MeetingId) -> laravel::Result<Vec<TrackRow>> {
    let recordings = db::table("meeting_recordings")
        .select(["id"])
        .filter(col("meeting_id").eq(id));
    db::table("meeting_recording_tracks")
        .filter(col("recording_id").is_in(recordings))
        .filter(col("state").is_in(TrackState::OPEN))
        .order_by(col("id").asc())
        .get()
        .await
}

/// How long a request to record a track may be out before another run takes it for lost, such as after its worker
/// died: longer than the media server may take to answer.
const REQUEST_SECONDS: i64 = 60;

/// How long a track stopped here must have run for its broken-off file to count as a missing part: a shorter one
/// held nothing the media server had written yet.
const UNHEARD_UNDER_MS: i64 = 1000;

/// How long the media server may take to stop a track: longer than it may take to answer.
const STOP_SECONDS: i64 = 15;

/// How long a track isn't asked for again after the media server broke its recording off.
const PAUSE_AFTER_FAILURE_MINUTES: i64 = 5;

/// How many tracks one run starts at most, so that it ends within a worker's time limit; another run goes on.
const STARTS_PER_RUN: usize = 10;

/// How long after a recording stopped a track the media server never reported on counts as failed.
const ABANDONED_AFTER_HOURS: i64 = 24;

/// Brings what the media server records of a meeting in line with its recording and its consents.
///
/// The package dispatches it after every change that may start or stop a track; an application runs it on its queue
/// worker.
#[derive(Clone, Debug, Queueable)]
pub struct SyncRecording {
    meeting_id: MeetingId,
}

impl SyncRecording {
    /// The job for the meeting `meeting_id`.
    #[must_use]
    pub const fn of(meeting_id: MeetingId) -> Self {
        Self { meeting_id }
    }

    /// The meeting it is about.
    #[must_use]
    pub const fn meeting_id(&self) -> MeetingId {
        self.meeting_id
    }
}

#[job(name = "meetings.sync_recording", tries = 3, backoff = [5.seconds(), 20.seconds()])]
impl SyncRecording {
    async fn handle(self, media: Inject<Media>) -> laravel::Result<()> {
        let id = self.meeting_id;
        let meeting: Option<MeetingRow> = db::table("meetings").filter(col("id").eq(id)).first().await?;
        let Some(room) = meeting.map(|meeting| meeting.room()) else {
            return Ok(());
        };
        let can_record = media.can_record();
        if !can_record && open_tracks(id).await?.is_empty() {
            // Nothing is recorded that could be stopped, and nothing can be started. Only what the room says may be out
            // of date, when the recording ended after its last track.
            return match latest_in(id).await? {
                Some(_) => announce(id, &room, &media).await,
                None => Ok(()),
            };
        }
        // Stopping comes first and waits for nothing: whoever withdrew isn't recorded on because a notice fails.
        let stopped = stop_unwanted(id, &room, &media).await;
        let shown = announce(id, &room, &media).await;
        if stopped.is_err() || shown.is_err() || !can_record {
            // Nobody is recorded before the room shows it, nor once the recording isn't set up any more.
            return stopped.and(shown);
        }
        let started = start_missing(id, &room, &media).await;
        // A consent withdrawn while its track was being started, and who is recorded now.
        let settled = stop_unwanted(id, &room, &media).await;
        let shown = announce(id, &room, &media).await;
        started.and(settled).and(shown)
    }

    /// Tells whoever follows the recording that the meeting isn't recorded as it should be.
    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        unavailable(self.meeting_id).await
    }
}

/// Tells whoever follows the recording of the meeting `id`, when it is recorded now, that someone who consented isn't.
async fn unavailable(id: MeetingId) -> laravel::Result<()> {
    let Some(running) = running_in(id).await? else {
        return Ok(());
    };
    RecordingUnavailable {
        meeting_id: id,
        recipients: following(id, running.id).await?,
    }
    .dispatch()
    .await
}

/// Who hears how `recording` of the meeting `id` fares: the hosts, and who started it while they take part.
async fn following(id: MeetingId, recording: RecordingId) -> laravel::Result<Vec<Member>> {
    let followed: RecordingRow = db::table("meeting_recordings")
        .filter(col("id").eq(recording))
        .first()
        .await?
        .or_abort(404)?;
    let starter = member_from(followed.started_by_kind, followed.started_by_id);
    let mut told = hosts_of(id).await?;
    if !told.contains(&starter) && participant(id, starter).await?.is_some() {
        told.push(starter);
    }
    Ok(told)
}

/// How often a notice is written again because what it says changed while it was written.
const NOTICE_ROUNDS: usize = 3;

/// Shows everyone in `room` whether the meeting `id` is recorded, and who. Two runs may write at once: each reads again
/// after it wrote, so that the last one to write has read the latest.
async fn announce(id: MeetingId, room: &RoomName, media: &Media) -> laravel::Result<()> {
    let mut notice = notice_for(id).await?;
    for _ in 0..NOTICE_ROUNDS {
        media.announce(room, &notice).await?;
        let latest = notice_for(id).await?;
        if latest == notice {
            break;
        }
        notice = latest;
    }
    Ok(())
}

/// What the room of the meeting `id` shows now. A track is shown until it stopped, however long that takes.
async fn notice_for(id: MeetingId) -> laravel::Result<RoomNotice> {
    let open = open_tracks(id).await?;
    let running = running_in(id).await?;
    if open.is_empty() && running.is_none() {
        return Ok(RoomNotice { recording: None });
    }
    let mut attendees = Vec::new();
    let mut transcribed = Vec::new();
    if !open.is_empty() {
        let answers = answers_in(id).await?;
        for track in &open {
            let Some(consent) = answers.iter().find(|consent| consent.id == track.consent_id) else {
                continue;
            };
            let attendee = consent.attendee();
            if track.keeps_sound && !attendees.contains(&attendee) {
                attendees.push(attendee);
            }
            if track.transcript_state.is_some() && !transcribed.contains(&attendee) {
                transcribed.push(attendee);
            }
        }
    }
    Ok(RoomNotice {
        recording: Some(Recorded {
            records: running.as_ref().map_or(Records::Sound, RecordingRow::records),
            attendees,
            transcribed,
            interrupted: running.is_some_and(|running| running.unavailable_since.is_some()),
        }),
    })
}

/// Stops what the media server records in `room` without a running recording and a consent, and closes the tracks it
/// doesn't record any more.
async fn stop_unwanted(id: MeetingId, room: &RoomName, media: &Media) -> laravel::Result<()> {
    // Read before the media server is asked: a track that starts meanwhile isn't taken for one that is over.
    let known: Vec<i64> = open_tracks(id)
        .await?
        .iter()
        .filter(|track| track.capture_id.is_some())
        .map(|track| track.id)
        .collect();
    let captures = media.captures(room).await?;
    let unwanted = {
        let captures = captures.clone();
        db::transaction_with_attempts(ATTEMPTS, async move |_| {
            locked(id).await?;
            settle(id, &known, &captures).await
        })
        .await?
    };
    let mut result = Ok(());
    for capture in unwanted {
        let stopped = match media.stop_recording(&capture.id).await {
            Ok(()) => captured(id, capture, CaptureState::Ended).await,
            Err(error) => Err(error),
        };
        // One that can't be stopped leaves none of the others running.
        result = result.and(stopped);
    }
    result
}

/// Brings the open tracks of the meeting `id`, whose row the caller locked, in line with `captures`, what the media
/// server records now; answers those nobody consented to, and those the running recording didn't ask for, such as one
/// of the recording before it.
async fn settle(id: MeetingId, known: &[i64], captures: &[Capture]) -> laravel::Result<Vec<Capture>> {
    let running = running_in(id).await?;
    let consents = match &running {
        Some(running) => consenting(id, running.records()).await?,
        None => Vec::new(),
    };
    let running = running.map(|running| running.id);
    let ids: Vec<&str> = captures.iter().map(|capture| capture.id.as_str()).collect();
    let kept: Vec<String> = db::table("meeting_recording_tracks")
        .filter(col("capture_id").is_in(&ids))
        .pluck("capture_id")
        .await?;
    let now = now()?;
    let lost = now - REQUEST_SECONDS.seconds();
    let mut wanted: Vec<&Capture> = Vec::new();
    for track in open_tracks(id).await? {
        let still_wanted = track.wanted_by(running, &consents);
        match captures.iter().find(|capture| track.is_of(capture, &kept)) {
            Some(capture) => {
                if track.capture_id.is_none() {
                    // Its answer got lost: it may have been recorded ever since it was asked for.
                    recording(id, &track, &capture.id, track.requested_at).await?;
                }
                if still_wanted {
                    wanted.push(capture);
                }
                let stop_asked_at = track.stop_asked_at(still_wanted, now);
                if stop_asked_at != track.stopped_at {
                    db::table("meeting_recording_tracks")
                        .filter(col("id").eq(track.id))
                        .update(values! { stopped_at: stop_asked_at })
                        .await?;
                }
            }
            None if known.contains(&track.id) => over(id, &track, TrackState::Ended).await?,
            // Its answer got lost, and the media server records nothing of it: it is asked again later.
            None if track.unanswered_since(lost) && still_wanted => wait(id, &track).await?,
            // Asked for, or waiting, for a recording that is over or a consent that is gone.
            None if track.unanswered_since(lost) || (track.state == TrackState::Waiting && !still_wanted) => {
                over(id, &track, TrackState::Failed).await?;
            }
            None => {}
        }
    }
    Ok(captures
        .iter()
        .filter(|capture| !wanted.contains(capture))
        .cloned()
        .collect())
}

/// Starts recording the microphones of everyone in `room` who consented and isn't recorded yet, each on its own: one
/// the media server refuses waits to be asked again, and the others are asked all the same.
///
/// A media server that refuses or can't be reached is no failure of the run: the room shows it, and the hosts hear of
/// it once.
async fn start_missing(id: MeetingId, room: &RoomName, media: &Media) -> laravel::Result<()> {
    if running_in(id).await?.is_none() {
        return Ok(());
    }
    let drained = cache::has(DRAINED).await?;
    let mut asked = 0;
    for microphone in media.microphones(room).await? {
        if asked == STARTS_PER_RUN {
            return SyncRecording::of(id).dispatch().await.map(drop);
        }
        let Some(request) = request_for(id, &microphone).await? else {
            continue;
        };
        if drained {
            refused_by_media_server(id, request.track_id).await?;
            continue;
        }
        match media
            .start_recording(room, &microphone.track, &request.file, &request.consent)
            .await
        {
            Ok(capture) => accepted(id, request.track_id, &capture).await?,
            Err(error) => {
                laravel::report(error);
                refused_by_media_server(id, request.track_id).await?;
            }
        }
        asked += 1;
    }
    Ok(())
}

/// A track to ask the media server for, kept as starting.
struct Request {
    track_id: i64,
    file: String,
    consent: Consented,
}

/// Keeps that `microphone` is about to be recorded, when the meeting `id` is and its attendee consents; nothing when
/// not, when it is recorded already or another run asks for it.
///
/// Each request has a row of its own: one whose answer got lost may have been taken on, and the name of the file it
/// then wrote stays in its row, for a withdrawal to mark.
async fn request_for(id: MeetingId, microphone: &Microphone) -> laravel::Result<Option<Request>> {
    let Microphone { attendee, track } = microphone.clone();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let Some(running) = running_in(id).await? else {
            return Ok(None);
        };
        let Some(consent) = consenting(id, running.records())
            .await?
            .into_iter()
            .find(|consent| consent.attendee() == attendee)
        else {
            return Ok(None);
        };
        let tracks = db::table("meeting_recording_tracks");
        let now = now()?;
        // Of the recording before this one, too: its track is stopped first.
        let open: Option<TrackRow> = tracks
            .clone()
            .filter(col("open_track_id").eq(track.as_str()))
            .first()
            .await?;
        if let Some(open) = open {
            let due = open.state == TrackState::Waiting
                && open.recording_id == running.id
                && open.records_for(&consent)
                && open.retry_at.is_some_and(|retry_at| retry_at <= now);
            if !due {
                return Ok(None);
            }
            // Asked again under the same name: an answer that got lost may have been taken on after all.
            tracks
                .filter(col("id").eq(open.id))
                .update(values! { state: TrackState::Starting, retry_at: None::<Timestamp>, requested_at: now })
                .await?;
            return Ok(Some(Request {
                track_id: open.id,
                file: open.file,
                consent,
            }));
        }
        let latest: Option<TrackRow> = tracks
            .clone()
            .filter(col("media_track_id").eq(track.as_str()))
            .filter(col("recording_id").eq(running.id))
            .order_by(col("id").desc())
            .first()
            .await?;
        let pause = now - PAUSE_AFTER_FAILURE_MINUTES.minutes();
        // One replaced by a track of another consent was stopped here, whatever the media server called its end.
        if latest.is_some_and(|latest| latest.records_for(&consent) && latest.broke_off_after(pause)) {
            return Ok(None);
        }
        // The name says nothing of who or what is in it.
        let file = format!("{}.ogg", laravel_rust_support::random_token(TRACK_TOKEN)?);
        let track_id = tracks
            .insert_get_id(
                values! {
                    recording_id: running.id,
                    consent_id: consent.consent_id(),
                    transcript_consent_id: consent.transcript_consent_id(),
                    keeps_sound: consent.keeps_sound(),
                    transcript_state: consent.is_transcribed().then_some(TranscriptState::Pending),
                    state: TrackState::Starting,
                    media_track_id: track.as_str(),
                    open_track_id: track.as_str(),
                    file: file.as_str(),
                    requested_at: now,
                    created_at: now,
                },
                "id",
            )
            .await?;
        Ok(Some(Request {
            track_id,
            file,
            consent,
        }))
    })
    .await
}

/// Keeps that the media server records the track `track_id` as `capture`. One closed meanwhile stays closed, and the
/// run stops its capture as one nobody wants.
async fn accepted(id: MeetingId, track_id: i64, capture: &CaptureId) -> laravel::Result<()> {
    let capture = capture.clone();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        match track(track_id).await? {
            Some(track) if track.state == TrackState::Starting => recording(id, &track, &capture, None).await,
            _ => Ok(()),
        }
    })
    .await
}

/// Keeps that the media server didn't take on the track `track_id`, or that its answer got lost: it waits to be asked
/// again.
async fn refused_by_media_server(id: MeetingId, track_id: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        match track(track_id).await? {
            Some(track) if track.state == TrackState::Starting => wait(id, &track).await,
            _ => Ok(()),
        }
    })
    .await
}

/// How long a track waits before the media server is asked for it again, by how often it was asked: never less than
/// a lost answer may take, so that two requests for it are never out at once.
const RETRY_AFTER_MINUTES: [i64; 4] = [1, 2, 5, 15];

/// Has the unanswered or refused `track` of the meeting `id`, whose row the caller locked, wait to be asked again,
/// and keeps that the media server can't record whoever consented.
async fn wait(id: MeetingId, track: &TrackRow) -> laravel::Result<()> {
    let attempts = track.attempts.saturating_add(1);
    let index = usize::try_from(attempts - 1)
        .unwrap_or(0)
        .min(RETRY_AFTER_MINUTES.len() - 1);
    let retry_at = now()? + RETRY_AFTER_MINUTES[index].minutes();
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! { state: TrackState::Waiting, attempts: attempts, retry_at: retry_at })
        .await?;
    let became_unavailable = db::table("meeting_recordings")
        .filter(col("id").eq(track.recording_id))
        .filter(col("running_key").is_not_null())
        .filter(col("unavailable_since").is_null())
        .update(values! { unavailable_since: now()? })
        .await?;
    if became_unavailable > 0 {
        unavailable(id).await?;
    }
    SyncRecording::of(id).dispatch().delay(retry_at).await.map(drop)
}

/// Keeps that the media server records again whoever consented, after it couldn't.
async fn available_again(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    let resumed = db::table("meeting_recordings")
        .filter(col("id").eq(recording))
        .filter(col("unavailable_since").is_not_null())
        .update(values! { unavailable_since: None::<Timestamp> })
        .await?;
    if resumed == 0 {
        return Ok(());
    }
    RecordingResumed {
        meeting_id: id,
        recipients: following(id, recording).await?,
    }
    .dispatch()
    .await
}

/// Whether the running recording of the meeting `id` still wants `track`.
async fn wanted(id: MeetingId, track: &TrackRow) -> laravel::Result<bool> {
    let Some(running) = running_in(id).await? else {
        return Ok(false);
    };
    let consents = consenting(id, running.records()).await?;
    Ok(track.wanted_by(Some(running.id), &consents))
}

async fn track(track_id: i64) -> laravel::Result<Option<TrackRow>> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track_id))
        .first()
        .await
}

/// Keeps what the media server reported of `capture` in the meeting `id`. A report that comes twice changes nothing
/// the second time; one that comes before the answer to the request it is about is kept all the same.
pub(crate) async fn captured(id: MeetingId, capture: Capture, state: CaptureState) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let Some(track) = track_of(&capture).await? else {
            // Nothing the package asked for: the next run stops it.
            return match state {
                CaptureState::Active { .. } => SyncRecording::of(id).dispatch().await.map(drop),
                CaptureState::Ended | CaptureState::Failed => Ok(()),
            };
        };
        match (state, track.state) {
            (CaptureState::Active { since }, TrackState::Starting) => {
                recording(id, &track, &capture.id, since).await?;
                // It may have been withdrawn or stopped before anyone knew that it started.
                SyncRecording::of(id).dispatch().await.map(drop)
            }
            (CaptureState::Active { since: Some(since) }, TrackState::Recording) => {
                db::table("meeting_recording_tracks")
                    .filter(col("id").eq(track.id))
                    .update(values! { started_at: since })
                    .await
                    .map(drop)
            }
            (CaptureState::Ended | CaptureState::Failed, TrackState::Starting | TrackState::Recording) => {
                if track.capture_id.is_none() {
                    recording(id, &track, &capture.id, track.requested_at).await?;
                }
                if state == CaptureState::Ended {
                    over(id, &track, TrackState::Ended).await?;
                } else if wanted(id, &track).await? {
                    over(id, &track, TrackState::Failed).await?;
                    unavailable(id).await?;
                } else if track.ran_too_short_to_hear(now()?) {
                    // Stopped here, and the report of it came before the stop was kept.
                    over(id, &track, TrackState::Empty).await?;
                } else {
                    over(id, &track, TrackState::Failed).await?;
                }
                SyncRecording::of(id).dispatch().await.map(drop)
            }
            // Given up or stopped here, and recorded all the same: the next run stops it.
            (CaptureState::Active { .. }, TrackState::Ended | TrackState::Failed) => {
                SyncRecording::of(id).dispatch().await.map(drop)
            }
            // Its answer got lost, and the media server had taken it on: its file is there.
            (CaptureState::Ended, TrackState::Failed) if track.capture_id.is_none() => {
                closed_as(id, &track, TrackState::Ended, &capture.id).await?;
                StoreRecordings::of(id).dispatch().await.map(drop)
            }
            // Stopped here first, and its file was still being written when it was to be kept: now it is there.
            (CaptureState::Ended, TrackState::Ended | TrackState::Lost) => {
                StoreRecordings::of(id).dispatch().await.map(drop)
            }
            // Stopped here so soon that the media server had nothing to write, as when a consent to the transcript
            // follows the one to the recording within moments and a track of both replaces it.
            (CaptureState::Failed, TrackState::Ended) if track.ran_too_short_to_hear(now()?) => {
                closed_as(id, &track, TrackState::Empty, &capture.id).await
            }
            // Never taken on, or stopped here first, and its file broke off after that.
            (CaptureState::Failed, TrackState::Ended | TrackState::Failed) => {
                closed_as(id, &track, TrackState::Failed, &capture.id).await
            }
            _ => Ok(()),
        }
    })
    .await
}

/// Keeps how the closed `track` really ended, and with which capture.
async fn closed_as(id: MeetingId, track: &TrackRow, state: TrackState, capture: &CaptureId) -> laravel::Result<()> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! { state: state, capture_id: capture.as_str() })
        .await?;
    match (state, track.transcript_state) {
        // A failed track is never stored, so nothing else would write it down: its part of the transcript is missing.
        (TrackState::Failed, Some(TranscriptState::Pending)) => {
            transcribing::not_transcribed(id, track.id, track.recording_id, true).await
        }
        // Nothing was said on it, so the transcript misses nothing.
        (TrackState::Empty, Some(TranscriptState::Pending)) => {
            transcribing::not_transcribed(id, track.id, track.recording_id, false).await
        }
        // Given up for its lost answer, and recorded after all: once its file is kept, it is written down.
        (TrackState::Ended, Some(TranscriptState::Failed)) => {
            transcribing::wait_again(track.id, track.recording_id, false).await
        }
        _ => Ok(()),
    }
}

/// The track `capture` records: the one it is kept with, the one that waits for an answer, or else the last one whose
/// answer never came.
async fn track_of(capture: &Capture) -> laravel::Result<Option<TrackRow>> {
    let tracks = db::table("meeting_recording_tracks");
    let known: Option<TrackRow> = tracks
        .clone()
        .filter(col("capture_id").eq(capture.id.as_str()))
        .first()
        .await?;
    if known.is_some() {
        return Ok(known);
    }
    let unanswered = tracks
        .filter(col("media_track_id").eq(capture.track.as_str()))
        .filter(col("capture_id").is_null())
        .order_by(col("id").desc());
    let waiting: Option<TrackRow> = unanswered
        .clone()
        .filter(col("open_track_id").is_not_null())
        .first()
        .await?;
    match waiting {
        Some(waiting) => Ok(Some(waiting)),
        None => unanswered.first().await,
    }
}

/// Keeps that `track` is recorded as `capture`, `since` then or now.
async fn recording(
    id: MeetingId,
    track: &TrackRow,
    capture: &CaptureId,
    since: Option<Timestamp>,
) -> laravel::Result<()> {
    let since = match since {
        Some(since) => since,
        None => now()?,
    };
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! {
            state: TrackState::Recording,
            capture_id: capture.as_str(),
            started_at: since,
            retry_at: None::<Timestamp>,
        })
        .await?;
    available_again(id, track.recording_id).await?;
    if let Some(attendee) = attendee_of(track).await? {
        TrackRecordingStarted {
            meeting_id: id,
            attendee,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Closes `track` as `state`: ended, failed or empty.
async fn over(id: MeetingId, track: &TrackRow, state: TrackState) -> laravel::Result<()> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! { state: state, open_track_id: None::<String>, retry_at: None::<Timestamp>, ended_at: now()? })
        .await?;
    if matches!(state, TrackState::Failed | TrackState::Empty)
        && track.transcript_state == Some(TranscriptState::Pending)
    {
        let missing = state == TrackState::Failed && track.capture_id.is_some();
        transcribing::not_transcribed(id, track.id, track.recording_id, missing).await?;
    }
    StoreRecordings::of(id).dispatch().await?;
    if let Some(attendee) = attendee_of(track).await? {
        TrackRecordingEnded {
            meeting_id: id,
            attendee,
            failed: state == TrackState::Failed,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

async fn attendee_of(track: &TrackRow) -> laravel::Result<Option<Attendee>> {
    crate::consents::attendee_of(track.consent_id).await
}

/// Runs [`SyncRecording`] for every meeting that is recorded or has an open track every five minutes: what a lost
/// report of the media server or a failure left behind is put right.
///
/// [`StoreRecordings`] runs as well for every meeting with files left to keep, delete or mix, a file that arrived after
/// its track was taken for lost included; and [`TranscribeTrack`](crate::TranscribeTrack) for every track that waits
/// to be written down and that no run took on or queued within the time a run may take.
///
/// A track whose recording stopped a day ago and that the media server still can't be asked about counts as failed.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct SweepRecordings;

#[job(name = "meetings.sweep_recordings", tries = 1)]
impl SweepRecordings {
    async fn handle(self, media: Inject<Media>) -> laravel::Result<()> {
        let open = db::table("meeting_recording_tracks")
            .select(["recording_id"])
            .filter(col("state").is_in(TrackState::OPEN));
        let due: Vec<DueRow> = db::table("meeting_recordings")
            .select(["id", "meeting_id", "ended_at"])
            .filter(col("running_key").is_not_null() | col("id").is_in(open))
            .order_by(col("id").asc())
            .get()
            .await?;
        let abandoned = now()? - ABANDONED_AFTER_HOURS.hours();
        for DueRow {
            id,
            meeting_id,
            ended_at,
        } in due
        {
            if ended_at.is_some_and(|ended| ended < abandoned) {
                abandon(meeting_id, id).await?;
            } else {
                SyncRecording::of(meeting_id).dispatch().await?;
            }
        }
        let mut keeping = meetings_with_files_to_keep().await?;
        if let Some(store) = media.store() {
            keeping.extend(meetings_with_late_files(store).await?);
            keeping.sort_unstable();
            keeping.dedup();
        }
        for meeting_id in keeping {
            StoreRecordings::of(meeting_id).dispatch().await?;
        }
        for track_id in transcribing::tracks_left_waiting().await? {
            transcribing::queue(track_id).await?;
        }
        Ok(())
    }
}

/// What holds off new tracks while the media server's recording service restarts.
const DRAINED: &str = "meetings.recordings.drained";

/// How long `meetings:recordings-drain` holds off new tracks.
const DRAIN_HOLD_MINUTES: i64 = 2;

/// Stops every track the media server records, waits until it has finished their files, and holds off new tracks for
/// two minutes: run it before the recording service restarts. The rooms say that their recording is interrupted, and
/// the runs after the hold record whoever consented again, in new tracks of the same recordings.
///
/// Fails when the media server refuses a stop or still records a track after `wait` seconds.
#[command("meetings:recordings-drain")]
pub async fn drain(
    media: Inject<Media>,
    console: &mut Console,
    /// How many seconds to wait for the media server to finish the files.
    #[arg(long, default_value_t = 60)]
    wait: u64,
) -> laravel::Result<u8> {
    cache::put(DRAINED, true, DRAIN_HOLD_MINUTES.minutes()).await?;
    let captured = db::table("meeting_recording_tracks")
        .select(["recording_id"])
        .filter(col("state").is_in(TrackState::OPEN))
        .filter(col("capture_id").is_not_null());
    let recorded = db::table("meeting_recordings")
        .select(["meeting_id"])
        .filter(col("id").is_in(captured));
    let rooms: Vec<MeetingRow> = db::table("meetings")
        .filter(col("id").is_in(recorded))
        .order_by(col("id").asc())
        .get()
        .await?;
    let mut stopping = Vec::new();
    let mut refused = 0;
    for meeting in &rooms {
        for track in open_tracks(meeting.id).await? {
            let Some(capture) = track.capture_id.map(CaptureId::new) else {
                continue;
            };
            match media.stop_recording(&capture).await {
                Ok(()) => stopping.push((meeting.room(), capture)),
                Err(error) => {
                    console.error(format!("The media server didn't stop {}: {error}", capture.as_str()));
                    refused += 1;
                }
            }
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(wait);
    loop {
        let mut still = Vec::new();
        for (room, capture) in stopping {
            if media.captures(&room).await?.iter().any(|running| running.id == capture) {
                still.push((room, capture));
            }
        }
        stopping = still;
        if stopping.is_empty() || std::time::Instant::now() >= deadline {
            break;
        }
        laravel::task::sleep(2.seconds()).await;
    }
    for meeting in &rooms {
        SyncRecording::of(meeting.id).dispatch().await?;
    }
    for (_, capture) in &stopping {
        console.error(format!("The media server still records {}.", capture.as_str()));
    }
    if refused > 0 || !stopping.is_empty() {
        return Ok(1);
    }
    console.success(format!(
        "Every track stopped in {} meetings. New tracks wait {DRAIN_HOLD_MINUTES} minutes: restart the recording \
         service now.",
        rooms.len()
    ));
    Ok(0)
}

/// The meetings with a track whose file waits to be kept or deleted, or a recording that waits to be mixed.
async fn meetings_with_files_to_keep() -> laravel::Result<Vec<MeetingId>> {
    let pending = db::table("meeting_recording_tracks")
        .select(["recording_id"])
        .filter(col("state").eq(TrackState::Ended) | (to_forget() & col("state").is_in(TrackState::CLOSED)));
    db::table("meeting_recordings")
        .select(["meeting_id"])
        .distinct()
        .filter(col("id").is_in(pending) | (col("needs_mix").eq(true) & col("ended_at").is_not_null()))
        .order_by(col("meeting_id").asc())
        .pluck("meeting_id")
        .await
}

#[derive(FromRow)]
struct DueRow {
    id: RecordingId,
    meeting_id: MeetingId,
    ended_at: Option<Timestamp>,
}

/// Closes the open tracks of `recording` in the meeting `id` as failed.
async fn abandon(id: MeetingId, recording: RecordingId) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let tracks: Vec<TrackRow> = db::table("meeting_recording_tracks")
            .filter(col("recording_id").eq(recording))
            .filter(col("state").is_in(TrackState::OPEN))
            .get()
            .await?;
        for track in &tracks {
            over(id, track, TrackState::Failed).await?;
        }
        Ok(())
    })
    .await
}
