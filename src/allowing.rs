//! Letting a scheduled meeting be recorded after it was scheduled, before its start or while it runs, and taking that
//! back as long as nothing of it was recorded. Nobody is recorded by it: a host still starts the recording, and each
//! attendee still consents on their own.

use laravel::db::{self, col, values};

use crate::attending::{hosting, members_of};
use crate::events::RecordingAllowed;
use crate::locking::{ATTEMPTS, locked, still_running, touched};
use crate::media::Media;
use crate::messages::{ONLY_IF_SCHEDULED, RECORDED_ALREADY, RECORDING_NOT_SET_UP};
use crate::refused::{not_now, refused};
use crate::{MeetingAccount, MeetingId, MeetingKind};

/// Lets the scheduled meeting `id` be recorded, as `by`, who hosts it; allowing it again changes nothing.
///
/// Whether `by` may record at all, [`MeetingAbility::Record`](crate::MeetingAbility::Record), is the application's to
/// say, as for [`start_recording`](crate::start_recording); the routes and the tools ask it.
///
/// # Errors
///
/// - `404` when the meeting isn't there or `by` doesn't take part in it.
/// - [`Refused`](crate::Refused) (`403`) when `by` doesn't host it, and for a call or a huddle: the application says
///   whether [those](crate::MeetingsServiceProvider::recording_calls_and_huddles) may be recorded.
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended, or when the media server isn't set up to record.
/// - The database's error.
pub async fn allow_recording(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    set_allowed(id, by, true).await
}

/// Lets the scheduled meeting `id` be recorded no more, as `by`, who hosts it; doing it again changes nothing.
///
/// Consents given until then stay, for when it is allowed again.
///
/// # Errors
///
/// - `404` and [`Refused`](crate::Refused) (`403`) as for [`allow_recording`].
/// - [`NotNow`](crate::NotNow) (`409`) once it has ended, and while it is recorded or a recording or transcript of it is
///   kept: whoever may listen, read or withdraw finds them at the meeting.
/// - The database's error.
pub async fn disallow_recording(id: MeetingId, by: &impl MeetingAccount) -> laravel::Result<()> {
    set_allowed(id, by, false).await
}

async fn set_allowed(id: MeetingId, by: &impl MeetingAccount, allowed: bool) -> laravel::Result<()> {
    let can_record = laravel::resolve::<Media>().await?.can_record();
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        hosting(&meeting, by).await?;
        if meeting.kind != MeetingKind::Scheduled {
            return Err(refused(ONLY_IF_SCHEDULED));
        }
        still_running(&meeting)?;
        if meeting.allows_recording == allowed {
            return Ok(());
        }
        if allowed && !can_record {
            return Err(not_now(RECORDING_NOT_SET_UP));
        }
        if !allowed && keeps_a_recording(id).await? {
            return Err(not_now(RECORDED_ALREADY));
        }
        db::table("meetings")
            .filter(col("id").eq(id))
            .update(values! { allows_recording: allowed })
            .await?;
        touched(id).await?;
        RecordingAllowed {
            meeting_id: id,
            allowed,
            by: by.member(),
            recipients: members_of(id).await?,
        }
        .dispatch()
        .await
    })
    .await
}

/// Whether the meeting `id` is recorded, or keeps a recording or a transcript, which outlives its recording.
async fn keeps_a_recording(id: MeetingId) -> laravel::Result<bool> {
    let kept = |table: &str| db::table(table).filter(col("meeting_id").eq(id)).exists();
    Ok(kept("meeting_recordings").await? || kept("meeting_transcripts").await?)
}
