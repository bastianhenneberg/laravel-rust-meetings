//! What runs in queued jobs: a call that rings out, a scheduled meeting whose time is over, and the media server's part
//! of a change, which may be slow.

use laravel::db;
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::{Span, Timestamp};
use serde::{Deserialize, Serialize};

use crate::attending::{Ending, answered, end_now, participant_rows_ringing};
use crate::locking::{ATTEMPTS, locked, now};
use crate::media::{Media, RoomName};
use crate::{Attendee, CallState, MeetingId, MeetingKind};

/// Marks a call that still rings as missed, once it rang for [`RING_SECONDS`](crate::RING_SECONDS); a call to one
/// person then ends.
///
/// The package dispatches it with every call; an application runs it on its queue worker.
#[derive(Debug, Queueable)]
pub struct MarkMissed {
    meeting_id: MeetingId,
}

impl MarkMissed {
    /// The job for the call `meeting_id`.
    #[must_use]
    pub const fn of(meeting_id: MeetingId) -> Self {
        Self { meeting_id }
    }

    /// The call it is about.
    #[must_use]
    pub const fn meeting_id(&self) -> MeetingId {
        self.meeting_id
    }
}

#[job(name = "meetings.mark_missed", tries = 3, backoff = 10.seconds())]
impl MarkMissed {
    async fn handle(self) -> laravel::Result<()> {
        let id = self.meeting_id;
        db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let meeting = match locked(id).await {
                Ok(meeting) => meeting,
                Err(error) if error.status() == StatusCode::NOT_FOUND => return Ok(()),
                Err(error) => return Err(error),
            };
            if meeting.ended_at.is_some() {
                return Ok(());
            }
            let ringing = participant_rows_ringing(id).await?;
            if ringing.is_empty() {
                return Ok(());
            }
            if meeting.kind == MeetingKind::Call {
                return end_now(&meeting, Ending::RangOut).await;
            }
            for participant in &ringing {
                answered(&meeting, participant, CallState::Missed).await?;
            }
            Ok(())
        })
        .await
    }
}

/// How long a scheduled meeting runs past its planned end before it ends by itself, and how long at least once it
/// started.
///
/// Until then an empty room leaves it open: who drops out, everyone at once included, comes back into the same meeting.
/// Calls and huddles end with their empty room instead.
pub const KEPT_OPEN_MINUTES: i64 = 60;

/// Ends a scheduled meeting at its time: [`KEPT_OPEN_MINUTES`] past its planned end, or a day after its planned start
/// without one, and closes its room.
///
/// The package dispatches it when the meeting starts; an application runs it on its queue worker.
#[derive(Debug, Queueable)]
pub struct EndScheduled {
    meeting_id: MeetingId,
}

impl EndScheduled {
    /// The job for the scheduled meeting `meeting_id`.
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

#[job(name = "meetings.end_scheduled", tries = 3, backoff = 10.seconds())]
impl EndScheduled {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let id = self.meeting_id;
        let early = db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let meeting = match locked(id).await {
                Ok(meeting) => meeting,
                Err(error) if error.status() == StatusCode::NOT_FOUND => return Ok(None),
                Err(error) => return Err(error),
            };
            let now = now()?;
            if meeting.ended_at.is_some() {
                return Ok(None);
            }
            match meeting.started_at.and_then(|started| meeting.ends_by_itself(started)) {
                Some(at) if at <= now => end_now(&meeting, Ending::TimeOver).await.map(|()| None),
                Some(at) => Ok(Some(whole_seconds_until(at, now))),
                None => Ok(None),
            }
        })
        .await?;
        // A run a moment early, as on a worker whose clock is behind, puts the job back rather than leave it open.
        if let Some(wait) = early {
            attempt.release(wait);
        }
        Ok(())
    }
}

/// How long until `at`, rounded up to a whole second: the queue waits in seconds, and a job that ran before `at`
/// would find the meeting not due yet.
pub(crate) fn whole_seconds_until(at: Timestamp, now: Timestamp) -> Span {
    let wait = (at.as_millisecond() - now.as_millisecond()).max(0);
    ((wait + 999) / 1000).seconds()
}

/// What the media server is told after a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Told {
    /// Close the room.
    Close,
    /// Take the attendee, as the room names them, out of it.
    Remove(String),
}

/// Tells the media server what a change of a meeting means for its room, once the change is committed: the request
/// doesn't wait for it, and a media server that is down for a moment is asked again.
#[derive(Debug, Queueable)]
pub struct TellMediaServer {
    room: RoomName,
    told: Told,
}

impl TellMediaServer {
    /// Close `room`, which ended.
    #[must_use]
    pub const fn close(room: RoomName) -> Self {
        Self {
            room,
            told: Told::Close,
        }
    }

    /// Take `attendee` out of `room`.
    #[must_use]
    pub fn remove(room: RoomName, attendee: Attendee) -> Self {
        Self {
            room,
            told: Told::Remove(attendee.to_string()),
        }
    }

    /// The room it is about.
    #[must_use]
    pub const fn room(&self) -> &RoomName {
        &self.room
    }

    /// Whether it closes the room, rather than taking someone out.
    #[must_use]
    pub fn closes(&self) -> bool {
        self.told == Told::Close
    }

    /// Whom it takes out of the room, when it does.
    #[must_use]
    pub fn removes(&self) -> Option<Attendee> {
        match &self.told {
            Told::Close => None,
            Told::Remove(identity) => identity.parse().ok(),
        }
    }
}

#[job(name = "meetings.tell_media_server", tries = 5, backoff = [5.seconds(), 30.seconds(), 2.minutes()])]
impl TellMediaServer {
    async fn handle(self, media: Inject<Media>) -> laravel::Result<()> {
        match &self.told {
            Told::Close => media.close_room(&self.room).await,
            Told::Remove(identity) => {
                let attendee = identity.parse::<Attendee>().map_err(|error| {
                    laravel::Error::msg(format!("a queued attendee no longer reads: {identity}: {error}"))
                })?;
                media.remove(&self.room, attendee).await
            }
        }
    }
}
