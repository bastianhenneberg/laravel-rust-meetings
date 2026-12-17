//! Recording a meeting: a host starts and stops it, and the sound of each attendee who consented is recorded on a
//! track of its own.
//!
//! What should be recorded is in the database; the media server does the recording. One job, [`SyncRecording`], brings
//! the second in line with the first, after every change and every few minutes: it stops what is recorded without a
//! consent or a running recording, whatever else fails, shows everyone in the room that the meeting is recorded, and
//! only then starts what is missing. It may run twice at once, late, or again after a failure, and ends with the same
//! result.

use laravel::Enum;
use laravel::Newtype;
use laravel::db::{self, FromRow, col, values};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use laravel_rust_chat::Member;
use serde::{Deserialize, Serialize};

use crate::attending::{hosting, hosts_of, members_of};
use crate::consents::{answers_in, consenting};
use crate::events::{
    RecordingEnded, RecordingStarted, RecordingUnavailable, TrackRecordingEnded, TrackRecordingStarted,
};
use crate::locking::{ATTEMPTS, locked, now, still_running};
use crate::media::{Capture, CaptureId, CaptureState, Media, Microphone, Recorded, RoomName, RoomNotice};
use crate::messages::{MEETING_NOT_STARTED, RECORDING_NOT_ALLOWED, RECORDING_NOT_SET_UP};
use crate::refused::{not_now, refused};
use crate::rows::{MeetingRow, MemberKind, columns_of, member_from};
use crate::{Attendee, Consented, MeetingAccount, MeetingId};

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

/// A recording of a meeting, from when a host started it until it stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingRecording"))]
pub struct Recording {
    /// The recording's key.
    #[cfg_attr(feature = "typescript", ts(type = "number"))]
    pub id: RecordingId,
    /// Whether it still runs.
    pub state: RecordingState,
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
    started_by_kind: MemberKind,
    started_by_id: i64,
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
}

impl RecordingRow {
    const fn into_recording(self) -> Recording {
        Recording {
            id: self.id,
            state: self.state,
            started_by: member_from(self.started_by_kind, self.started_by_id),
            started_at: self.started_at,
            ended_at: self.ended_at,
        }
    }
}

/// Where the recording of one attendee's track stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
enum TrackState {
    /// The media server is being asked for it.
    Starting,
    /// The media server records it.
    Recording,
    /// It is over.
    Ended,
    /// The media server didn't take it on, or broke off.
    Failed,
}

impl TrackState {
    const OPEN: [Self; 2] = [Self::Starting, Self::Recording];
}

#[derive(FromRow)]
struct TrackRow {
    id: i64,
    recording_id: RecordingId,
    consent_id: i64,
    state: TrackState,
    media_track_id: String,
    capture_id: Option<String>,
    created_at: Timestamp,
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

    /// Whether the media server took it on and broke it off after `then`.
    fn broke_off_after(&self, then: Timestamp) -> bool {
        self.state == TrackState::Failed && self.capture_id.is_some() && self.ended_at.is_some_and(|ended| ended > then)
    }
}

/// Starts recording the meeting `id`, as `by`, who hosts it: everyone in the room is shown that it is recorded and
/// asked for their consent, and whoever gave it is recorded.
///
/// Starting it again while it runs changes nothing.
///
/// Whether `by` may record at all, [`MeetingAbility::Record`](crate::MeetingAbility::Record), is the application's to
/// say; the routes and the tools ask it.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it or it was scheduled without recording.
/// - [`NotNow`](crate::NotNow) (`409`) before anyone joined, once it has ended, or when the media server isn't set up
///   to record.
/// - The database's error.
pub async fn start_recording(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<Recording> {
    let can_record = laravel::resolve::<Media>().await?.can_record();
    let by_member = by.member();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        still_running(&meeting)?;
        if !meeting.allows_recording {
            return Err(refused(RECORDING_NOT_ALLOWED));
        }
        if !can_record {
            return Err(not_now(RECORDING_NOT_SET_UP));
        }
        if meeting.started_at.is_none() {
            return Err(not_now(MEETING_NOT_STARTED));
        }
        if let Some(running) = running_in(id).await? {
            return Ok(running.into_recording());
        }
        let now = now()?;
        let (kind, member_id) = columns_of(by_member)?;
        let recording_id = RecordingId::new(
            db::table("meeting_recordings")
                .insert_get_id(
                    values! {
                        meeting_id: id,
                        state: RecordingState::Running,
                        running_key: id,
                        started_by_kind: kind,
                        started_by_id: member_id,
                        started_at: now,
                    },
                    "id",
                )
                .await?,
        );
        RecordingStarted {
            meeting_id: id,
            recording_id,
            by: by_member,
            recipients: members_of(id).await?,
        }
        .dispatch()
        .await?;
        SyncRecording::of(id).dispatch().await?;
        Ok(Recording {
            id: recording_id,
            state: RecordingState::Running,
            started_by: by_member,
            started_at: now,
            ended_at: None,
        })
    })
    .await
}

/// Stops recording the meeting `id`, as `by`, who hosts it; the meeting goes on. Stopping it again changes nothing.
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
        hosting(&meeting, by).await?;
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
        .update(values! { state: RecordingState::Ended, running_key: None::<i64>, ended_at: now()? })
        .await?;
    RecordingEnded {
        meeting_id: id,
        recording_id: running.id,
        by,
        recipients: members_of(id).await?,
    }
    .dispatch()
    .await?;
    SyncRecording::of(id).dispatch().await.map(drop)
}

/// Has the media server follow a change in the meeting `id`, when it is recorded now.
pub(crate) async fn sync_if_running(id: MeetingId) -> laravel::Result<()> {
    if running_in(id).await?.is_some() {
        SyncRecording::of(id).dispatch().await?;
    }
    Ok(())
}

/// Marks everything recorded with the consent `consent_id` as withdrawn at `now`: what still runs is stopped, and what
/// is kept is to be deleted.
pub(crate) async fn withdraw_tracks(consent_id: i64, now: Timestamp) -> laravel::Result<()> {
    db::table("meeting_recording_tracks")
        .filter(col("consent_id").eq(consent_id))
        .filter(col("withdrawn_at").is_null())
        .update(values! { withdrawn_at: now })
        .await
        .map(drop)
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

    /// Tells the hosts that the meeting isn't recorded as it should be.
    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        unavailable(self.meeting_id).await
    }
}

/// Tells the hosts of the meeting `id`, when it is recorded now, that someone who consented isn't.
async fn unavailable(id: MeetingId) -> laravel::Result<()> {
    if running_in(id).await?.is_none() {
        return Ok(());
    }
    RecordingUnavailable {
        meeting_id: id,
        recipients: hosts_of(id).await?,
    }
    .dispatch()
    .await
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
    if open.is_empty() && running_in(id).await?.is_none() {
        return Ok(RoomNotice { recording: None });
    }
    let mut attendees = Vec::new();
    if !open.is_empty() {
        let answers = answers_in(id).await?;
        for track in &open {
            if let Some(consent) = answers.iter().find(|consent| consent.id == track.consent_id)
                && !attendees.contains(&consent.attendee())
            {
                attendees.push(consent.attendee());
            }
        }
    }
    Ok(RoomNotice {
        recording: Some(Recorded { attendees }),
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
    let running = running_in(id).await?.map(|running| running.id);
    let consents = consenting(id).await?;
    let ids: Vec<&str> = captures.iter().map(|capture| capture.id.as_str()).collect();
    let kept: Vec<String> = db::table("meeting_recording_tracks")
        .filter(col("capture_id").is_in(&ids))
        .pluck("capture_id")
        .await?;
    let lost = now()? - REQUEST_SECONDS.seconds();
    let mut wanted: Vec<&Capture> = Vec::new();
    for track in open_tracks(id).await? {
        match captures.iter().find(|capture| track.is_of(capture, &kept)) {
            Some(capture) => {
                if track.capture_id.is_none() {
                    recording(id, &track, &capture.id, None).await?;
                }
                if running == Some(track.recording_id)
                    && track.withdrawn_at.is_none()
                    && consents.iter().any(|consent| consent.consent_id() == track.consent_id)
                {
                    wanted.push(capture);
                }
            }
            None if known.contains(&track.id) => over(id, &track, TrackState::Ended).await?,
            None if track.capture_id.is_none() && track.created_at < lost => {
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

/// Starts recording the microphones of everyone in `room` who consented and isn't recorded yet. The first one the media
/// server refuses ends the run, which is tried again: it has no room for the others either.
async fn start_missing(id: MeetingId, room: &RoomName, media: &Media) -> laravel::Result<()> {
    if running_in(id).await?.is_none() {
        return Ok(());
    }
    let mut started = 0;
    for microphone in media.microphones(room).await? {
        if started == STARTS_PER_RUN {
            return SyncRecording::of(id).dispatch().await.map(drop);
        }
        let Some(request) = request_for(id, &microphone).await? else {
            continue;
        };
        match media
            .start_recording(room, &microphone.track, &request.file, &request.consent)
            .await
        {
            Ok(capture) => accepted(id, request.track_id, &capture).await?,
            Err(error) => {
                refused_by_media_server(id, request.track_id).await?;
                return Err(error);
            }
        }
        started += 1;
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
/// Each request has a row of its own: one whose answer got lost may have been taken on, and the name of the file it then
/// wrote stays in its row, for a withdrawal to mark.
async fn request_for(id: MeetingId, microphone: &Microphone) -> laravel::Result<Option<Request>> {
    let Microphone { attendee, track } = microphone.clone();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let Some(running) = running_in(id).await? else {
            return Ok(None);
        };
        let Some(consent) = consenting(id)
            .await?
            .into_iter()
            .find(|consent| consent.attendee() == attendee)
        else {
            return Ok(None);
        };
        let tracks = db::table("meeting_recording_tracks");
        // Of the recording before this one, too: its track is stopped first.
        let open = tracks.clone().filter(col("open_track_id").eq(track.as_str()));
        if open.exists().await? {
            return Ok(None);
        }
        let latest: Option<TrackRow> = tracks
            .clone()
            .filter(col("media_track_id").eq(track.as_str()))
            .filter(col("recording_id").eq(running.id))
            .order_by(col("id").desc())
            .first()
            .await?;
        let now = now()?;
        let pause = now - PAUSE_AFTER_FAILURE_MINUTES.minutes();
        if latest.is_some_and(|latest| latest.broke_off_after(pause)) {
            return Ok(None);
        }
        // The name says nothing of who or what is in it.
        let file = format!("{}.ogg", laravel_rust_support::random_token(40)?);
        let track_id = tracks
            .insert_get_id(
                values! {
                    recording_id: running.id,
                    consent_id: consent.consent_id(),
                    state: TrackState::Starting,
                    media_track_id: track.as_str(),
                    open_track_id: track.as_str(),
                    file: file.as_str(),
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

/// Keeps that the media server didn't take on the track `track_id`, or that its answer got lost.
async fn refused_by_media_server(id: MeetingId, track_id: i64) -> laravel::Result<()> {
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        match track(track_id).await? {
            Some(track) if track.state == TrackState::Starting => over(id, &track, TrackState::Failed).await,
            _ => Ok(()),
        }
    })
    .await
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
                let failed = state == CaptureState::Failed;
                if track.capture_id.is_none() {
                    recording(id, &track, &capture.id, None).await?;
                }
                over(id, &track, if failed { TrackState::Failed } else { TrackState::Ended }).await?;
                if failed && track.withdrawn_at.is_none() {
                    unavailable(id).await?;
                }
                SyncRecording::of(id).dispatch().await.map(drop)
            }
            // Given up or stopped here, and recorded all the same: the next run stops it.
            (CaptureState::Active { .. }, TrackState::Ended | TrackState::Failed) => {
                SyncRecording::of(id).dispatch().await.map(drop)
            }
            // Its answer got lost, and the media server had taken it on: its file is there.
            (CaptureState::Ended, TrackState::Failed) if track.capture_id.is_none() => {
                closed_as(&track, TrackState::Ended, &capture.id).await
            }
            // Never taken on, or stopped here first, and its file broke off after that.
            (CaptureState::Failed, TrackState::Ended | TrackState::Failed) => {
                closed_as(&track, TrackState::Failed, &capture.id).await
            }
            _ => Ok(()),
        }
    })
    .await
}

/// Keeps how the closed `track` really ended, and with which capture.
async fn closed_as(track: &TrackRow, state: TrackState, capture: &CaptureId) -> laravel::Result<()> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! { state: state, capture_id: capture.as_str() })
        .await
        .map(drop)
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
        .update(values! { state: TrackState::Recording, capture_id: capture.as_str(), started_at: since })
        .await?;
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

/// Closes `track` as `state`, ended or failed.
async fn over(id: MeetingId, track: &TrackRow, state: TrackState) -> laravel::Result<()> {
    db::table("meeting_recording_tracks")
        .filter(col("id").eq(track.id))
        .update(values! { state: state, open_track_id: None::<String>, ended_at: now()? })
        .await?;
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

/// Runs [`SyncRecording`] for every meeting that is recorded or has an open track, every five minutes: what a lost
/// report of the media server or a failure left behind is put right.
///
/// A track whose recording stopped a day ago and that the media server still can't be asked about counts as failed.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct SweepRecordings;

#[job(name = "meetings.sweep_recordings", tries = 1)]
impl SweepRecordings {
    async fn handle(self) -> laravel::Result<()> {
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
        Ok(())
    }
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
