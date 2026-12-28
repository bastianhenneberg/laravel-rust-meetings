//! Keeping what was recorded: each track is taken from where the media server wrote it, encrypted with a key of its
//! own, and its plain file deleted; the tracks of a recording are mixed into one file to listen to; and all of it is
//! deleted when its time is up, when a host deletes it, or as soon as someone withdraws their consent.
//!
//! One job, [`StoreRecordings`], brings the files of a meeting in line with its rows, after every change and when the
//! sweep finds work left: it may run twice at once, late, or again after a failure, and ends with the same result.
//! Each run encrypts into a file of its own name, and only the run that finds the track still waiting keeps its file;
//! the other deletes its own. What a crash leaves behind, the daily prune deletes.

use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, FromRow, col, values};
use laravel::prelude::*;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::storage;
use laravel::stream::TryStreamExt;
use laravel::task;
use laravel::time::Timestamp;
use laravel_rust_chat::Member;

use crate::MeetingId;
use crate::events::{RecordingDeleted, TrackLost};
use crate::expiring::abandoned;
use crate::locking::{ATTEMPTS, locked, locked_if_there, now};
use crate::recordings::{RecordingId, TrackState};
use crate::sealing::{Damaged, FileKey, Sealed, seal};
use crate::transcribing::{self, TranscriptState};

/// How many days a recording is kept after it ended: from 1 to 365.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetentionDays(u16);

impl RetentionDays {
    /// What the plan of a meeting app says unless asked otherwise: thirty days.
    pub const DEFAULT: Self = Self(30);

    /// A year, as long as anything is kept: what transcripts are kept for unless asked otherwise.
    pub const YEAR: Self = Self(365);

    /// `days`, when it is from 1 to 365.
    ///
    /// # Errors
    ///
    /// [`RetentionInvalid`] for 0 or more than 365.
    pub const fn new(days: u16) -> Result<Self, RetentionInvalid> {
        match days {
            1..=365 => Ok(Self(days)),
            _ => Err(RetentionInvalid),
        }
    }

    /// The days.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// A number of days to keep recordings or transcripts that isn't from 1 to 365.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RetentionInvalid;

impl fmt::Display for RetentionInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("recordings and transcripts are kept for 1 to 365 days")
    }
}

impl std::error::Error for RetentionInvalid {}

/// Where an application keeps what its meetings record, and for how long.
///
/// Both disks are local: the media server writes into the first, and a recording is played from any point of the
/// second. Files on the second are encrypted, each with a key of its own that only the database keeps, itself encrypted
/// with the application's key.
///
/// The two disks belong to the recordings alone, each in a folder of its own: the daily prune deletes the files named
/// like a recording that no row keeps any more, and the application doesn't start when the disks share a folder.
///
/// ```
/// use laravel_rust_meetings::{RecordingStore, RetentionDays};
///
/// # fn example() -> Result<(), laravel_rust_meetings::RetentionInvalid> {
/// let store = RecordingStore::new("meeting-inbox", "meeting-recordings").kept_for(RetentionDays::new(30)?);
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct RecordingStore {
    inbox: String,
    store: String,
    retention: RetentionDays,
    ffmpeg: String,
}

impl RecordingStore {
    /// Recordings the media server writes to the disk `inbox`, kept encrypted on the disk `store` for
    /// [`RetentionDays::DEFAULT`], and mixed with the program `ffmpeg`.
    pub fn new(inbox: impl Into<String>, store: impl Into<String>) -> Self {
        Self {
            inbox: inbox.into(),
            store: store.into(),
            retention: RetentionDays::DEFAULT,
            ffmpeg: "ffmpeg".to_owned(),
        }
    }

    /// The same, with recordings kept for `days` after they ended.
    pub const fn kept_for(mut self, days: RetentionDays) -> Self {
        self.retention = days;
        self
    }

    /// The same, mixing with the program at `path`.
    pub fn mixing_with(mut self, path: impl Into<String>) -> Self {
        self.ffmpeg = path.into();
        self
    }

    /// How long recordings are kept.
    #[must_use]
    pub const fn retention(&self) -> RetentionDays {
        self.retention
    }

    /// Both disks, configured and local, as `filesystems` names them: the media server writes into a folder, and a
    /// player reads from any point. Neither lies in the other's folder: the disks belong to the recordings alone, and
    /// this holds an application to that before it keeps anything. Nothing would be lost on a shared folder, since the
    /// daily prune deletes only what is named like a file of this package, and no file of the inbox is named like one
    /// of the store.
    ///
    /// A relative root is taken from `base_path`, as the framework opens a local disk.
    pub(crate) fn check(&self, filesystems: &Filesystems, base_path: &Path) -> laravel::Result<()> {
        let [inbox, store] = [&self.inbox, &self.store].map(|disk| match filesystems.disks.get(disk) {
            Some(DiskConfig::Local(local)) => Ok(std::path::absolute(base_path.join(&local.root))?),
            Some(_) => Err(not_local(disk)),
            None => Err(laravel::Error::msg(format!(
                "Recordings are kept on the disk `{disk}`, which isn't configured."
            ))),
        });
        let (inbox, store) = (inbox?, store?);
        if inbox.starts_with(&store) || store.starts_with(&inbox) {
            return Err(laravel::Error::msg(format!(
                "Recordings need two disks of their own, and the disks `{}` and `{}` share a folder.",
                self.inbox, self.store
            )));
        }
        Ok(())
    }

    pub(crate) fn inbox_path(&self, file: &str) -> laravel::Result<PathBuf> {
        local_path(&self.inbox, file)
    }

    pub(crate) fn store_path(&self, file: &str) -> laravel::Result<PathBuf> {
        local_path(&self.store, file)
    }
}

fn local_path(disk: &str, file: &str) -> laravel::Result<PathBuf> {
    storage::disk(disk)?.path(file)?.ok_or_else(|| not_local(disk))
}

fn not_local(disk: &str) -> laravel::Error {
    laravel::Error::msg(format!(
        "Recordings are kept on local disks only, and the disk `{disk}` isn't one."
    ))
}

/// How long after a track ended its file may still be on its way from the media server.
const ARRIVING_SECONDS: i64 = 120;

/// How long the name the media server is told to write a track under is, before `.ogg`.
pub(crate) const TRACK_TOKEN: usize = 40;

/// How long the part of an encrypted track's name is that sets each run apart.
const RUN_TOKEN: usize = 16;

/// How long the random part of a mix's name is.
const MIX_TOKEN: usize = 32;

/// A new name for the encrypted file of a track: one of its own for every run that encrypts it.
fn sealed_name(recording: RecordingId, file: &str) -> laravel::Result<String> {
    let stem = file.rsplit('/').next().unwrap_or(file);
    let stem = stem.strip_suffix(".ogg").unwrap_or(stem);
    Ok(format!(
        "{}/{stem}-{}.sealed",
        recording.get(),
        laravel_rust_support::random_token(RUN_TOKEN)?
    ))
}

#[derive(FromRow)]
struct KeptTrack {
    id: i64,
    recording_id: RecordingId,
    consent_id: i64,
    state: TrackState,
    file: String,
    sealed_file: Option<String>,
    ended_at: Option<Timestamp>,
    withdrawn_at: Option<Timestamp>,
    keeps_sound: bool,
    transcript_state: Option<TranscriptState>,
}

impl KeptTrack {
    /// Whether its files are to be deleted: it was withdrawn, or it was recorded for a transcript alone and isn't
    /// waiting to be written down any more. A lost one stays, in case its file comes after all.
    fn is_to_forget(&self) -> bool {
        self.withdrawn_at.is_some()
            || (!self.keeps_sound
                && self.transcript_state != Some(TranscriptState::Pending)
                && self.state != TrackState::Lost)
    }
}

/// The condition that a track's files are to be deleted, as [`KeptTrack::is_to_forget`] says.
pub(crate) fn to_forget() -> db::Condition {
    col("withdrawn_at").is_not_null()
        | (col("keeps_sound").eq(false)
            & col("transcript_state").ne(TranscriptState::Pending)
            & col("state").ne(TrackState::Lost))
}

/// Takes what the media server recorded of a meeting into the store, deletes what was withdrawn, and mixes each
/// recording that is complete.
///
/// The package dispatches it when a track ends, when the media server reports its file as written, when a consent is
/// withdrawn, and when the sweep finds work left; an application runs it on its queue worker.
#[derive(Clone, Debug, Queueable)]
pub struct StoreRecordings {
    meeting_id: MeetingId,
}

impl StoreRecordings {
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

#[job(name = "meetings.store_recordings", tries = 5, backoff = [10.seconds(), 1.minutes(), 5.minutes()])]
impl StoreRecordings {
    async fn handle(self, media: Inject<crate::media::Media>) -> laravel::Result<()> {
        let Some(store) = media.store() else {
            return Ok(());
        };
        let id = self.meeting_id;
        for track in tracks_to_keep(id).await? {
            if track.is_to_forget() {
                forget_track(id, &track, store).await?;
            } else {
                take(id, &track, store).await?;
            }
        }
        for recording in recordings_to_mix(id).await? {
            mix(id, recording, store).await?;
        }
        Ok(())
    }
}

/// The states of a track whose file is still to be taken: ended, or taken for lost and arriving late after all.
const TAKEN_FROM: [TrackState; 2] = [TrackState::Ended, TrackState::Lost];

/// The tracks of the meeting `id` with work to do: ones whose file waits to be taken, and ones whose files are to be
/// deleted.
async fn tracks_to_keep(id: MeetingId) -> laravel::Result<Vec<KeptTrack>> {
    let recordings = db::table("meeting_recordings")
        .select(["id"])
        .filter(col("meeting_id").eq(id));
    db::table("meeting_recording_tracks")
        .filter(col("recording_id").is_in(recordings))
        .filter(col("state").is_in(TAKEN_FROM) | (to_forget() & col("state").is_in(TrackState::CLOSED)))
        .order_by(col("id").asc())
        .get()
        .await
}

/// Takes the file of `track` into the store. A file that hasn't arrived yet is left to the next run, which the media
/// server's report of it starts, or [`SweepRecordings`](crate::SweepRecordings) should that not come; one that hasn't in
/// time, the track is lost for, until it comes, and then it is written down after all. An empty file is no more than
/// none: the media server leaves one for a track it got no sound for, and it goes once the track is lost.
async fn take(id: MeetingId, track: &KeptTrack, store: &RecordingStore) -> laravel::Result<()> {
    let plain = store.inbox_path(&track.file)?;
    if !arrived(&plain).await? {
        let arriving = now()? - ARRIVING_SECONDS.seconds();
        let overdue = track.state == TrackState::Ended && track.ended_at.is_none_or(|ended| ended <= arriving);
        if overdue {
            lost(id, track).await?;
        }
        if overdue || track.state == TrackState::Lost {
            remove_empty(&plain).await?;
        }
        return Ok(());
    }
    let key = FileKey::generate()?;
    let name = sealed_name(track.recording_id, &track.file)?;
    let sealed = store.store_path(&name)?;
    let (from, to, key_text) = (plain.clone(), sealed.clone(), key.to_text());
    let sealing = task::spawn_blocking(move || {
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)?;
        }
        seal(&from, &to, &FileKey::from_text(&key_text)?)
    })
    .await?;
    if let Err(error) = sealing {
        // Another run took the file and deleted it while this one read it.
        return if still_to_take(track.id).await? {
            Err(error)
        } else {
            Ok(())
        };
    }
    let encrypted_key = laravel::crypt::encrypt_string(&key.to_text())?;
    let (track_id, recording_id, kept_as) = (track.id, track.recording_id, name.clone());
    let transcribed = track.transcript_state.is_some();
    // Lost, it was given up as missing from the transcript: now that it came, it waits to be written down again.
    let given_up = track.state == TrackState::Lost && track.transcript_state == Some(TranscriptState::Failed);
    let kept = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let changed = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .filter(col("state").is_in(TAKEN_FROM))
            .filter(col("withdrawn_at").is_null())
            .update(values! {
                state: TrackState::Stored,
                sealed_file: kept_as.as_str(),
                key: encrypted_key.as_str(),
                stored_at: now()?,
            })
            .await?;
        if changed > 0 {
            needs_mix(recording_id).await?;
            if given_up {
                transcribing::wait_again(track_id, recording_id, true).await?;
            }
            if transcribed {
                transcribing::queue(track_id).await?;
            }
        }
        Ok(changed > 0)
    })
    .await?;
    if !kept {
        // Withdrawn meanwhile, or taken by another run: whatever is left, that run or the next deletes.
        return remove(&sealed).await;
    }
    remove(&plain).await
}

/// The meetings with a track that was taken for lost and whose file arrived after all.
pub(crate) async fn meetings_with_late_files(store: &RecordingStore) -> laravel::Result<Vec<MeetingId>> {
    #[derive(FromRow)]
    struct LostTrack {
        recording_id: RecordingId,
        file: String,
    }
    let lost: Vec<LostTrack> = db::table("meeting_recording_tracks")
        .select(["recording_id", "file"])
        .filter(col("state").eq(TrackState::Lost))
        .filter(col("withdrawn_at").is_null())
        .get()
        .await?;
    let mut late = Vec::new();
    for track in lost {
        if arrived(&store.inbox_path(&track.file)?).await? {
            late.push(track.recording_id);
        }
    }
    if late.is_empty() {
        return Ok(Vec::new());
    }
    db::table("meeting_recordings")
        .select(["meeting_id"])
        .distinct()
        .filter(col("id").is_in(late))
        .order_by(col("meeting_id").asc())
        .pluck("meeting_id")
        .await
}

async fn still_to_take(track: i64) -> laravel::Result<bool> {
    let left = db::table("meeting_recording_tracks")
        .filter(col("id").eq(track))
        .filter(col("state").is_in(TAKEN_FROM))
        .filter(col("withdrawn_at").is_null())
        .count()
        .await?;
    Ok(left > 0)
}

/// Keeps that the file of `track` never arrived.
async fn lost(id: MeetingId, track: &KeptTrack) -> laravel::Result<()> {
    let (track_id, recording_id, consent_id) = (track.id, track.recording_id, track.consent_id);
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let changed = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .filter(col("state").eq(TrackState::Ended))
            .update(values! { state: TrackState::Lost })
            .await?;
        if changed == 0 {
            return Ok(());
        }
        transcribing::not_transcribed(id, track_id, recording_id, true).await?;
        let Some(attendee) = crate::consents::attendee_of(consent_id).await? else {
            return Ok(());
        };
        TrackLost {
            meeting_id: id,
            recording_id,
            attendee,
        }
        .dispatch()
        .await
    })
    .await
}

/// Deletes the files of `track`, withdrawn or written down, the one it was recorded into as well, and its row; the
/// recording is mixed anew.
async fn forget_track(id: MeetingId, track: &KeptTrack, store: &RecordingStore) -> laravel::Result<()> {
    remove(&store.inbox_path(&track.file)?).await?;
    if let Some(sealed) = &track.sealed_file {
        remove(&store.store_path(sealed)?).await?;
    }
    let (track_id, recording_id) = (track.id, track.recording_id);
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let deleted = db::table("meeting_recording_tracks")
            .filter(col("id").eq(track_id))
            .filter(to_forget())
            .delete()
            .await?;
        if deleted > 0 {
            needs_mix(recording_id).await?;
        }
        Ok(())
    })
    .await
}

async fn needs_mix(recording: RecordingId) -> laravel::Result<()> {
    db::table("meeting_recordings")
        .filter(col("id").eq(recording))
        .update(values! { needs_mix: true })
        .await
        .map(drop)
}

/// The recordings of the meeting `id` that are over, whose tracks are all kept or closed, and whose mix is out of date.
async fn recordings_to_mix(id: MeetingId) -> laravel::Result<Vec<RecordingId>> {
    let unsettled = db::table("meeting_recording_tracks")
        .select(["recording_id"])
        .filter(col("state").is_in([
            TrackState::Starting,
            TrackState::Waiting,
            TrackState::Recording,
            TrackState::Ended,
        ]));
    db::table("meeting_recordings")
        .filter(col("meeting_id").eq(id))
        .filter(col("ended_at").is_not_null())
        .filter(col("needs_mix").eq(true))
        .filter(col("id").is_not_in(unsettled))
        .order_by(col("id").asc())
        .pluck("id")
        .await
}

#[derive(FromRow)]
struct StoredTrack {
    id: i64,
    sealed_file: String,
    key: laravel::crypt::Encrypted<String>,
    started_at: Option<Timestamp>,
    ended_at: Option<Timestamp>,
}

#[derive(FromRow)]
struct MixRow {
    mix_file: Option<String>,
}

/// How long ffmpeg may take for one recording: far more than the few seconds four hours of sound take.
const MIXING_MINUTES: i64 = 10;

/// Mixes the stored tracks of `recording` into one file, each at the time it started, and replaces the mix before it.
async fn mix(id: MeetingId, recording: RecordingId, store: &RecordingStore) -> laravel::Result<()> {
    let tracks: Vec<StoredTrack> = db::table("meeting_recording_tracks")
        .select(["id", "sealed_file", "key", "started_at", "ended_at"])
        .filter(col("recording_id").eq(recording))
        .filter(col("state").eq(TrackState::Stored))
        .filter(col("keeps_sound").eq(true))
        .order_by(col("id").asc())
        .get()
        .await?;
    let ids: Vec<i64> = tracks.iter().map(|track| track.id).collect();
    let mixed = match mixed_from(&tracks) {
        Some(timing) => match mix_files(recording, &tracks, &timing, store).await {
            Ok(mixed) => Some(mixed),
            // A track was withdrawn and its file deleted while it was read: the run that did mixes again.
            Err(_) if stored_tracks(recording).await? != ids => return Ok(()),
            Err(error) => {
                let broken = broken(&tracks, store).await?;
                if broken.is_empty() {
                    return Err(error);
                }
                // Mixed again, they would break each run: their sound is lost, and the others' is mixed without it.
                for (track, loss) in broken {
                    lost_in_store(id, track, loss, store).await?;
                }
                return StoreRecordings::of(id).dispatch().await.map(drop);
            }
        },
        None => None,
    };
    let (new_file, new_key, duration_ms) = match &mixed {
        Some((file, key, duration_ms)) => (Some(file.clone()), Some(key.clone()), Some(*duration_ms)),
        None => (None, None, None),
    };
    let replaced = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        if stored_tracks(recording).await? != ids {
            // A track was deleted or stored meanwhile: this mix is out of date already, and the next run mixes again.
            return Ok(None);
        }
        let before: Option<MixRow> = db::table("meeting_recordings")
            .select(["mix_file"])
            .filter(col("id").eq(recording))
            .first()
            .await?;
        db::table("meeting_recordings")
            .filter(col("id").eq(recording))
            .update(values! {
                mix_file: new_file.as_deref(),
                mix_key: new_key.as_deref(),
                mixed_at: new_file.as_ref().map(|_| now()).transpose()?,
                duration_ms: duration_ms,
                needs_mix: false,
            })
            .await?;
        Ok(Some(before.and_then(|before| before.mix_file)))
    })
    .await?;
    if let Some(old) = replaced {
        if let Some(old) = old {
            remove(&store.store_path(&old)?).await?;
        }
        Ok(())
    } else {
        if let Some((file, _, _)) = mixed {
            remove(&store.store_path(&file)?).await?;
        }
        StoreRecordings::of(id).dispatch().await.map(drop)
    }
}

async fn stored_tracks(recording: RecordingId) -> laravel::Result<Vec<i64>> {
    db::table("meeting_recording_tracks")
        .filter(col("recording_id").eq(recording))
        .filter(col("state").eq(TrackState::Stored))
        .filter(col("keeps_sound").eq(true))
        .order_by(col("id").asc())
        .pluck("id")
        .await
}

/// When each track starts in the mix, in milliseconds, and how long the mix lasts; nothing without tracks.
struct Timing {
    offsets: Vec<i64>,
    duration_ms: i64,
}

fn mixed_from(tracks: &[StoredTrack]) -> Option<Timing> {
    let start = tracks.iter().filter_map(|track| track.started_at).min()?;
    let end = tracks.iter().filter_map(|track| track.ended_at).max()?;
    let offsets = tracks
        .iter()
        .map(|track| {
            track
                .started_at
                .map_or(0, |at| at.as_millisecond() - start.as_millisecond())
        })
        .collect();
    Some(Timing {
        offsets,
        duration_ms: (end.as_millisecond() - start.as_millisecond()).max(0),
    })
}

/// The filter that mixes `offsets.len()` inputs, each delayed by its offset in milliseconds.
pub(crate) fn mix_filter(offsets: &[i64]) -> String {
    let delayed: Vec<String> = offsets
        .iter()
        .enumerate()
        .map(|(index, offset)| format!("[{index}:a]adelay={}:all=1[a{index}]", offset.max(&0)))
        .collect();
    let inputs = (0..offsets.len()).fold(String::new(), |mut inputs, index| {
        let _ = write!(inputs, "[a{index}]");
        inputs
    });
    format!(
        "{};{inputs}amix=inputs={}:normalize=0:duration=longest,alimiter=limit=0.95[mix]",
        delayed.join(";"),
        offsets.len()
    )
}

/// Why the stored file of a track can't be mixed, whenever it is tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loss {
    /// Its seal holds, but ffmpeg can't read the sound in it, such as a file the media server broke off mid-block: the
    /// file is deleted.
    Unreadable,
    /// Its seal is broken: the file was changed or cut on the disk. It stays, for whoever looks into the disk, until
    /// its recording is deleted.
    Damaged,
}

/// The tracks among `tracks` that can't be read on their own, and why.
async fn broken<'a>(
    tracks: &'a [StoredTrack],
    store: &RecordingStore,
) -> laravel::Result<Vec<(&'a StoredTrack, Loss)>> {
    let work = WorkFolder::new()?;
    let mut broken = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        let plain = match unsealed(track, index, &work, store).await {
            Ok(plain) => plain,
            Err(error) if error.is::<Damaged>() => {
                broken.push((track, Loss::Damaged));
                continue;
            }
            Err(error) => return Err(error),
        };
        let read = Process::new([
            store.ffmpeg.clone(),
            "-nostdin".to_owned(),
            "-loglevel".to_owned(),
            "error".to_owned(),
            "-i".to_owned(),
            path_text(&plain)?,
            "-f".to_owned(),
            "null".to_owned(),
            "-".to_owned(),
        ])
        .timeout(MIXING_MINUTES.minutes())
        .run()
        .await?;
        remove(&plain).await?;
        if !read.successful() {
            broken.push((track, Loss::Unreadable));
        }
    }
    Ok(broken)
}

/// Keeps that the stored file of `track` holds no sound that can be read, and deletes it when it is unreadable.
async fn lost_in_store(id: MeetingId, track: &StoredTrack, loss: Loss, store: &RecordingStore) -> laravel::Result<()> {
    let track_id = track.id;
    let changed = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        locked(id).await?;
        let kept: Option<KeptAs> = db::table("meeting_recording_tracks")
            .select(["recording_id", "consent_id"])
            .filter(col("id").eq(track_id))
            .filter(col("state").eq(TrackState::Stored))
            .first()
            .await?;
        let Some(kept) = kept else {
            return Ok(false);
        };
        let row = db::table("meeting_recording_tracks").filter(col("id").eq(track_id));
        match loss {
            Loss::Unreadable => {
                row.update(values! { state: TrackState::Lost, sealed_file: None::<String>, key: None::<String> })
                    .await?
            }
            Loss::Damaged => row.update(values! { state: TrackState::Lost }).await?,
        };
        needs_mix(kept.recording_id).await?;
        transcribing::not_transcribed(id, track_id, kept.recording_id, true).await?;
        if let Some(attendee) = crate::consents::attendee_of(kept.consent_id).await? {
            TrackLost {
                meeting_id: id,
                recording_id: kept.recording_id,
                attendee,
            }
            .dispatch()
            .await?;
        }
        Ok(true)
    })
    .await?;
    if changed && loss == Loss::Unreadable {
        remove(&store.store_path(&track.sealed_file)?).await?;
    }
    Ok(())
}

#[derive(FromRow)]
struct KeptAs {
    recording_id: RecordingId,
    consent_id: i64,
}

/// Decrypts `track` into `work` as the input numbered `index`, and answers where.
async fn unsealed(
    track: &StoredTrack,
    index: usize,
    work: &WorkFolder,
    store: &RecordingStore,
) -> laravel::Result<PathBuf> {
    let sealed = store.store_path(&track.sealed_file)?;
    let plain = work.path.join(format!("{index}.ogg"));
    let key_text = track.key.as_str().to_owned();
    let target = plain.clone();
    task::spawn_blocking(move || Sealed::open(&sealed, &FileKey::from_text(&key_text)?)?.unseal_into(&target))
        .await??;
    Ok(plain)
}

/// Decrypts the tracks into a folder of its own, mixes them, and encrypts the mix; answers its file, its key as the
/// database keeps it, and its length.
async fn mix_files(
    recording: RecordingId,
    tracks: &[StoredTrack],
    timing: &Timing,
    store: &RecordingStore,
) -> laravel::Result<(String, String, i64)> {
    let work = WorkFolder::new()?;
    let mut command = vec![
        store.ffmpeg.clone(),
        "-nostdin".to_owned(),
        "-hide_banner".to_owned(),
        "-loglevel".to_owned(),
        "error".to_owned(),
    ];
    for (index, track) in tracks.iter().enumerate() {
        let plain = unsealed(track, index, &work, store).await?;
        command.extend(["-i".to_owned(), path_text(&plain)?]);
    }
    let mixed = work.path.join("mix.ogg");
    command.extend([
        "-filter_complex".to_owned(),
        mix_filter(&timing.offsets),
        "-map".to_owned(),
        "[mix]".to_owned(),
        "-c:a".to_owned(),
        "libopus".to_owned(),
        "-b:a".to_owned(),
        "64k".to_owned(),
        "-ac".to_owned(),
        "1".to_owned(),
        path_text(&mixed)?,
    ]);
    Process::new(command)
        .timeout(MIXING_MINUTES.minutes())
        .run()
        .await?
        .ensure_successful()?;
    let file = format!(
        "{}/mix-{}.sealed",
        recording.get(),
        laravel_rust_support::random_token(MIX_TOKEN)?
    );
    let key = FileKey::generate()?;
    let target = store.store_path(&file)?;
    let key_text = key.to_text();
    task::spawn_blocking(move || seal(&mixed, &target, &FileKey::from_text(&key_text)?)).await??;
    Ok((
        file,
        laravel::crypt::encrypt_string(&key.to_text())?,
        timing.duration_ms,
    ))
}

fn path_text(path: &Path) -> laravel::Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| laravel::Error::msg("a path for mixing isn't text"))
}

/// The prefix of the folders sound is decrypted into for mixing.
const WORK_PREFIX: &str = "meetings-mix-";

/// A folder only this process reads, for decrypted sound while it is mixed; deleted when dropped, whatever happened.
struct WorkFolder {
    path: PathBuf,
}

impl WorkFolder {
    fn new() -> laravel::Result<Self> {
        let path = std::env::temp_dir().join(format!("{WORK_PREFIX}{}", laravel_rust_support::random_token(24)?));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Self { path })
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        // Best effort: what a crash left behind, the daily prune deletes.
        drop(std::fs::remove_dir_all(&self.path));
    }
}

/// How old a folder of decrypted sound is when the daily prune takes it for left behind by a crash.
const WORK_LEFT_AFTER_HOURS: u64 = 1;

/// Deletes the folders of decrypted sound a crashed worker left behind.
fn remove_left_work() -> laravel::Result<()> {
    let limit = std::time::Duration::from_secs(WORK_LEFT_AFTER_HOURS * 3600);
    for entry in std::fs::read_dir(std::env::temp_dir())? {
        let entry = entry?;
        let is_work = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(WORK_PREFIX));
        if !is_work {
            continue;
        }
        // A run that finished meanwhile deleted its folder itself.
        let removed = entry.metadata().and_then(|found| {
            if found.modified()?.elapsed().is_ok_and(|age| age > limit) {
                std::fs::remove_dir_all(entry.path())?;
            }
            Ok(())
        });
        match removed {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

#[derive(FromRow)]
struct DueRecording {
    id: RecordingId,
    meeting_id: MeetingId,
}

/// How many recordings the daily prune deletes per query.
const PRUNED_AT_ONCE: u64 = 100;

/// Deletes every recording whose time is up, once a day: its files, their keys and its rows.
///
/// The time of one of a meeting that is over and that nobody takes part in any more is up at once.
///
/// The consents and their history stay, as the proof of what was recorded and why. Then it deletes what no row keeps
/// any more.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct PruneRecordings;

#[job(name = "meetings.prune_recordings", tries = 3, backoff = [1.minutes(), 10.minutes()])]
impl PruneRecordings {
    async fn handle(self, media: Inject<crate::media::Media>) -> laravel::Result<()> {
        task::spawn_blocking(remove_left_work).await??;
        let Some(store) = media.store() else {
            return Ok(());
        };
        // In hours: a timestamp has no calendar days.
        let due = now()? - (i64::from(store.retention().get()) * 24).hours();
        // Nor one whose sound still waits to be written down: it goes once it is.
        let open = db::table("meeting_recording_tracks").select(["recording_id"]).filter(
            col("state").is_in([TrackState::Starting, TrackState::Waiting, TrackState::Recording])
                | col("transcript_state").eq(TranscriptState::Pending),
        );
        loop {
            let recordings: Vec<DueRecording> = db::table("meeting_recordings")
                .select(["id", "meeting_id"])
                .filter(col("ended_at").is_not_null())
                .filter(col("ended_at").lt(due) | col("meeting_id").is_in(abandoned()))
                .filter(col("id").is_not_in(open.clone()))
                .order_by(col("id").asc())
                .limit(PRUNED_AT_ONCE)
                .get()
                .await?;
            if recordings.is_empty() {
                return remove_left_files(store).await;
            }
            for recording in recordings {
                // Another prune may have taken the meeting since the list was read: nothing is left to delete.
                delete_if_there(recording.meeting_id, recording.id, None, store).await?;
            }
        }
    }
}

/// Deletes the recording `recording` of the meeting `id` with all its files, keys and rows; `by` is the host who did,
/// nobody when its time was up; `404` when the meeting isn't there. A track still waiting to be written down is missing
/// from the transcript, which stays.
///
/// The files go once the rows are gone: a mix that finishes meanwhile finds its recording gone and deletes its own
/// file.
pub(crate) async fn delete(
    id: MeetingId,
    recording: RecordingId,
    by: Option<Member>,
    store: &RecordingStore,
) -> laravel::Result<()> {
    delete_if_there(id, recording, by, store).await?.or_abort(404)
}

/// Deletes the recording as [`delete`] does, for a job that may run after its meeting was deleted; nothing then.
async fn delete_if_there(
    id: MeetingId,
    recording: RecordingId,
    by: Option<Member>,
    store: &RecordingStore,
) -> laravel::Result<Option<()>> {
    #[derive(FromRow)]
    struct FileRow {
        file: String,
        sealed_file: Option<String>,
    }
    let deleted = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        if locked_if_there(id).await?.is_none() {
            return Ok(None);
        }
        let waiting: Vec<i64> = db::table("meeting_recording_tracks")
            .filter(col("recording_id").eq(recording))
            .filter(col("transcript_state").eq(TranscriptState::Pending))
            .pluck("id")
            .await?;
        for track in waiting {
            transcribing::not_transcribed(id, track, recording, true).await?;
        }
        let tracks: Vec<FileRow> = db::table("meeting_recording_tracks")
            .select(["file", "sealed_file"])
            .filter(col("recording_id").eq(recording))
            .get()
            .await?;
        let mix: Option<MixRow> = db::table("meeting_recordings")
            .select(["mix_file"])
            .filter(col("id").eq(recording))
            .first()
            .await?;
        db::table("meeting_recording_tracks")
            .filter(col("recording_id").eq(recording))
            .delete()
            .await?;
        let deleted = db::table("meeting_recordings")
            .filter(col("id").eq(recording))
            .delete()
            .await?;
        if deleted > 0 {
            RecordingDeleted {
                meeting_id: id,
                recording_id: recording,
                by,
            }
            .dispatch()
            .await?;
        }
        Ok(Some((tracks, mix.and_then(|mix| mix.mix_file))))
    })
    .await?;
    let Some((tracks, mix)) = deleted else {
        return Ok(None);
    };
    for track in &tracks {
        remove(&store.inbox_path(&track.file)?).await?;
        if let Some(sealed) = &track.sealed_file {
            remove(&store.store_path(sealed)?).await?;
        }
    }
    if let Some(file) = mix {
        remove(&store.store_path(&file)?).await?;
    }
    remove_folder(store.store_path(&recording.get().to_string())?).await?;
    Ok(Some(()))
}

/// Deletes the folder at `path` when it is empty; one with a file a run still writes, the daily prune deletes later.
async fn remove_folder(path: PathBuf) -> laravel::Result<()> {
    task::spawn_blocking(move || match std::fs::remove_dir(&path) {
        Err(error) if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Err(error),
        _ => Ok(()),
    })
    .await?
    .map_err(Into::into)
}

/// How old a file is when the daily prune takes it for left behind: no run takes this long.
const LEFT_AFTER_HOURS: i64 = 1;

/// Deletes the files no row keeps, once they are an hour old: plain ones of tracks that were withdrawn, failed, or
/// kept by a run that crashed before it deleted them; encrypted ones a crashed run left half written or beside; and
/// the folders this leaves empty. It touches only what is named as this package names its files, so whatever else
/// lies on the disks stays.
async fn remove_left_files(store: &RecordingStore) -> laravel::Result<()> {
    let mut waiting = TrackState::OPEN.to_vec();
    waiting.extend(TAKEN_FROM);
    let plain: HashSet<String> = db::table("meeting_recording_tracks")
        .filter(col("state").is_in(waiting))
        .filter(col("withdrawn_at").is_null())
        .pluck::<String>("file")
        .await?
        .into_iter()
        .collect();
    remove_unkept(&store.inbox, &plain, is_inbox_file).await?;
    let mut sealed: HashSet<String> = db::table("meeting_recording_tracks")
        .filter(col("sealed_file").is_not_null())
        .pluck::<String>("sealed_file")
        .await?
        .into_iter()
        .collect();
    sealed.extend(
        db::table("meeting_recordings")
            .filter(col("mix_file").is_not_null())
            .pluck::<String>("mix_file")
            .await?,
    );
    remove_unkept(&store.store, &sealed, is_store_file).await?;
    let folders: Vec<String> = storage::disk(&store.store)?.directories("").try_collect().await?;
    for folder in folders.iter().filter(|folder| is_recording_folder(folder)) {
        remove_folder(store.store_path(folder)?).await?;
    }
    Ok(())
}

async fn remove_unkept(disk: &str, kept: &HashSet<String>, ours: fn(&str) -> bool) -> laravel::Result<()> {
    let disk = storage::disk(disk)?;
    let left = now()? - LEFT_AFTER_HOURS.hours();
    let files: Vec<String> = disk.all_files("").try_collect().await?;
    for file in files.iter().filter(|file| ours(file) && !kept.contains(*file)) {
        let Some(modified) = disk.last_modified(file).await? else {
            continue;
        };
        if Timestamp::try_from(modified)? < left {
            disk.delete(file).await?;
        }
    }
    Ok(())
}

/// Whether `file` is named as the media server is told to write a track into the inbox: `<token>.ogg`.
fn is_inbox_file(file: &str) -> bool {
    file.strip_suffix(".ogg")
        .is_some_and(|track| is_token(track, TRACK_TOKEN))
}

/// Whether `file` is named as a run encrypts into the store, a track as `<recording>/<track>-<run>.sealed` and a mix
/// as `<recording>/mix-<token>.sealed`, each `.partial` while it is written.
fn is_store_file(file: &str) -> bool {
    let Some((folder, name)) = file.split_once('/') else {
        return false;
    };
    let Some(stem) = name.strip_suffix(".sealed").or_else(|| name.strip_suffix(".partial")) else {
        return false;
    };
    let mix = stem.strip_prefix("mix-").is_some_and(|mix| is_token(mix, MIX_TOKEN));
    let track = stem
        .split_once('-')
        .is_some_and(|(track, run)| is_token(track, TRACK_TOKEN) && is_token(run, RUN_TOKEN));
    is_recording_folder(folder) && (mix || track)
}

fn is_token(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn is_recording_folder(folder: &str) -> bool {
    !folder.is_empty() && folder.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a file with sound in it lies at `path`: not just any file, as an empty one holds none.
async fn arrived(path: &Path) -> laravel::Result<bool> {
    let path = path.to_owned();
    task::spawn_blocking(move || match std::fs::metadata(&path) {
        Ok(file) => Ok(file.len() > 0),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    })
    .await?
    .map_err(Into::into)
}

/// Deletes the file at `path` when it is empty.
async fn remove_empty(path: &Path) -> laravel::Result<()> {
    let path = path.to_owned();
    task::spawn_blocking(move || match std::fs::metadata(&path) {
        Ok(file) if file.len() == 0 => std::fs::remove_file(&path),
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    })
    .await?
    .map_err(Into::into)
}

/// Deletes the file at `path`; one that isn't there is fine.
async fn remove(path: &Path) -> laravel::Result<()> {
    let path = path.to_owned();
    task::spawn_blocking(move || match std::fs::remove_file(&path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    })
    .await?
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_track_is_delayed_to_when_it_started() {
        assert_eq!(
            mix_filter(&[0, 1250]),
            "[0:a]adelay=0:all=1[a0];[1:a]adelay=1250:all=1[a1];[a0][a1]amix=inputs=2:normalize=0:duration=longest,\
             alimiter=limit=0.95[mix]"
        );
    }

    #[test]
    fn only_what_is_named_like_a_recording_is_ours() {
        let token = |len: usize| "aZ09".repeat(len).chars().take(len).collect::<String>();
        let (track, run, mix) = (token(TRACK_TOKEN), token(RUN_TOKEN), token(MIX_TOKEN));
        assert!(is_inbox_file(&format!("{track}.ogg")));
        let short = token(TRACK_TOKEN - 1);
        for other in [
            "podcast.ogg",
            &format!("{short}.ogg"),
            &format!("notes/{track}.ogg"),
            &format!("{track}.ogg.bak"),
        ] {
            assert!(!is_inbox_file(other), "{other}");
        }
        assert!(is_store_file(&format!("12/{track}-{run}.sealed")));
        assert!(is_store_file(&format!("12/{track}-{run}.partial")));
        assert!(is_store_file(&format!("12/mix-{mix}.sealed")));
        assert!(is_store_file(&format!("12/mix-{mix}.partial")));
        for other in [
            "2024/holiday-1.partial",
            &format!("12/{track}-{}.sealed", token(RUN_TOKEN - 1)),
            &format!("12/mix-{}.sealed", token(MIX_TOKEN + 1)),
            &format!("12/mix-{run}.sealed"),
            &format!("12/{track}-{run}.sealed.bak"),
            &format!("x/{track}-{run}.sealed"),
            &format!("{track}-{run}.sealed"),
            &format!("12/a/{track}-{run}.sealed"),
            "avatars/ada.png",
        ] {
            assert!(!is_store_file(other), "{other}");
        }
    }

    #[test]
    fn a_retention_is_from_one_to_365_days() {
        assert_eq!(RetentionDays::new(0), Err(RetentionInvalid));
        assert_eq!(RetentionDays::new(366), Err(RetentionInvalid));
        assert_eq!(RetentionDays::new(30).map(RetentionDays::get), Ok(30));
    }
}
