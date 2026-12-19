//! Doing again what was deleted or withdrawn, after an older state of the database came back from a backup.

use laravel::db::{self, FromRow, col};
use laravel::time::Timestamp;

use crate::consents::{ConsentKind, withdraw_again};
use crate::locking::{ATTEMPTS, locked_if_there};
use crate::media::Media;
use crate::messages::{RECORDING_RUNNING, TRANSCRIPT_RUNNING};
use crate::recordings::RecordingId;
use crate::refused::not_now;
use crate::transcripts::TranscriptId;
use crate::{Attendee, MeetingId, storing, transcripts};

/// A withdrawal or a deletion an application's log kept, as its events told it: [`ConsentChanged`] with
/// [`Withdrawn`](crate::ConsentAnswer::Withdrawn), [`RecordingDeleted`], [`TranscriptDeleted`].
///
/// [`ConsentChanged`]: crate::ConsentChanged
/// [`RecordingDeleted`]: crate::RecordingDeleted
/// [`TranscriptDeleted`]: crate::TranscriptDeleted
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Erasure {
    /// `attendee` withdrew their consent to `kind` in the meeting, or a host did on their request.
    ConsentWithdrawn {
        /// The meeting.
        meeting: MeetingId,
        /// Who consented.
        attendee: Attendee,
        /// To what.
        kind: ConsentKind,
    },
    /// The recording was deleted.
    RecordingDeleted {
        /// The meeting.
        meeting: MeetingId,
        /// The recording.
        recording: RecordingId,
    },
    /// The transcript was deleted.
    TranscriptDeleted {
        /// The meeting.
        meeting: MeetingId,
        /// The transcript.
        transcript: TranscriptId,
    },
}

/// What [`erase_again`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Erased {
    /// It deleted or withdrew it again, and the events say so as the first time, with nobody who did it.
    Again,
    /// There was nothing to do: it is deleted or withdrawn already.
    Already,
    /// What is there now came after the log's entry, under a key used again or as a new answer, and stays.
    Newer,
}

/// Deletes or withdraws again what the log says was deleted or withdrawn at `logged_at`, after a backup older than that
/// was restored; done once more, it changes nothing.
///
/// A recording or transcript started after `logged_at` is another one than the log's, and a consent given after it is
/// a newer answer, in that meeting or in another under its key again: they stay, as a backup gives its keys out again.
///
/// # Errors
///
/// - `409` while the recording is still recorded: it ends within minutes
///   ([`SweepRecordings`](crate::SweepRecordings)), then this deletes it.
/// - The database's or the disk's error.
pub async fn erase_again(erasure: Erasure, logged_at: Timestamp) -> laravel::Result<Erased> {
    match erasure {
        Erasure::ConsentWithdrawn {
            meeting,
            attendee,
            kind,
        } => {
            db::transaction_with_attempts(ATTEMPTS, async move |_| match locked_if_there(meeting).await? {
                None => Ok(Erased::Already),
                Some(row) => withdraw_again(&row, attendee, kind, logged_at).await,
            })
            .await
        }
        Erasure::RecordingDeleted { meeting, recording } => delete_recording_again(meeting, recording, logged_at).await,
        Erasure::TranscriptDeleted { meeting, transcript } => {
            db::transaction_with_attempts(ATTEMPTS, async move |_| {
                if locked_if_there(meeting).await?.is_none() {
                    return Ok(Erased::Already);
                }
                let row: Option<Kept> = kept("meeting_transcripts", meeting, transcript.get()).await?;
                match row {
                    None => Ok(Erased::Already),
                    Some(row) if row.started_at > logged_at => Ok(Erased::Newer),
                    Some(Kept { ended_at: None, .. }) => Err(not_now(TRANSCRIPT_RUNNING)),
                    Some(_) => transcripts::delete(meeting, transcript, None)
                        .await
                        .map(|()| Erased::Again),
                }
            })
            .await
        }
    }
}

async fn delete_recording_again(
    meeting: MeetingId,
    recording: RecordingId,
    logged_at: Timestamp,
) -> laravel::Result<Erased> {
    match kept("meeting_recordings", meeting, recording.get()).await? {
        None => Ok(Erased::Already),
        Some(row) if row.started_at > logged_at => Ok(Erased::Newer),
        Some(Kept { ended_at: None, .. }) => Err(not_now(RECORDING_RUNNING)),
        Some(_) => {
            let media = laravel::resolve::<Media>().await?;
            let store = media
                .store()
                .ok_or_else(|| laravel::Error::msg("recordings are kept, but no store is set to delete them from"))?;
            storing::delete(meeting, recording, None, store).await?;
            Ok(Erased::Again)
        }
    }
}

#[derive(FromRow)]
struct Kept {
    started_at: Timestamp,
    ended_at: Option<Timestamp>,
}

/// The recording or transcript `id` in `table`, if the meeting `meeting` still has it.
async fn kept(table: &str, meeting: MeetingId, id: i64) -> laravel::Result<Option<Kept>> {
    db::table(table)
        .select(["started_at", "ended_at"])
        .filter(col("id").eq(id))
        .filter(col("meeting_id").eq(meeting))
        .first()
        .await
}
