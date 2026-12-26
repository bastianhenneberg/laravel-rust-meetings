//! What runs in queued jobs: a call that rings out, a scheduled meeting whose time is over, the sweep that ends what
//! nobody ended, and the media server's part of a change, which may be slow.

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::{Span, Timestamp};
use laravel_rust_chat::{CallId, CallRecord, Member, post_call};
use serde::{Deserialize, Serialize};

use crate::attending::{Ending, answered, end_now, participant, participant_rows_ringing};
use crate::creating::MAX_MONTHS_AHEAD;
use crate::locking::{ATTEMPTS, locked_if_there, now};
use crate::media::{Media, RoomName};
use crate::rows::{HUDDLE_OR_CALL_HOURS, MeetingRow, UNTOUCHED_DAYS};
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
            let Some(meeting) = locked_if_there(id).await? else {
                return Ok(());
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

/// Writes a call between two people that was missed into their direct conversation in the chat, once.
///
/// The package dispatches it with the change that marks the call as missed, so it runs after that change is kept, and
/// a chat that can't be written to never takes it back. Who was deleted since gets no line.
#[derive(Debug, Queueable)]
pub struct NoteMissedCall {
    meeting_id: MeetingId,
    caller: Member,
    missed_by: Member,
}

impl NoteMissedCall {
    /// The job for the call `meeting_id` of `caller`, which `missed_by` missed.
    #[must_use]
    pub const fn of(meeting_id: MeetingId, caller: Member, missed_by: Member) -> Self {
        Self {
            meeting_id,
            caller,
            missed_by,
        }
    }

    /// The call it is about.
    #[must_use]
    pub const fn meeting_id(&self) -> MeetingId {
        self.meeting_id
    }

    /// Who called.
    #[must_use]
    pub const fn caller(&self) -> Member {
        self.caller
    }

    /// Who missed it.
    #[must_use]
    pub const fn missed_by(&self) -> Member {
        self.missed_by
    }
}

#[job(name = "meetings.note_missed_call", tries = 5, backoff = [5.seconds(), 30.seconds(), 2.minutes()])]
impl NoteMissedCall {
    async fn handle(self) -> laravel::Result<()> {
        // The chat would open a new conversation for an account that is gone; one it forgot itself it answers `404`.
        let called = participant(self.meeting_id, self.missed_by).await?;
        let (Some(called), Some(_)) = (called, participant(self.meeting_id, self.caller).await?) else {
            return Ok(());
        };
        let call = CallId::new(self.meeting_id.get());
        match post_call(CallRecord::missed(call, self.caller, self.missed_by, called.invited_at)).await {
            Err(error) if error.status() == StatusCode::NOT_FOUND => Ok(()),
            posted => posted.map(drop),
        }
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
/// The package dispatches it when the meeting starts; an application runs it on its queue worker. A meeting deleted
/// in between, as when its last member's account went, leaves it nothing to end: it succeeds without doing anything.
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
            let Some(meeting) = locked_if_there(id).await? else {
                return Ok(None);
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

/// How long a huddle or a call stays quiet before [`SweepMeetings`] asks whether its room is still open.
///
/// Quiet is from when it began, or someone last joined or was invited: a room opens once the request that joined
/// committed, and a sweep in between would find none.
pub const ROOM_ASKED_AFTER_MINUTES: i64 = 10;

/// How many scheduled meetings the sweep looks at per query.
const SWEPT_AT_ONCE: u64 = 100;

/// Ends every meeting that is over without anyone ending it, every minute, so that it can't outlive its time limit
/// ([`PruneMeetings`](crate::PruneMeetings) counts from its end):
///
/// - A scheduled meeting that never started ends when it missed its time: at its planned end, a day after its planned
///   start without one (planned at most [`MAX_MONTHS_AHEAD`](crate::MAX_MONTHS_AHEAD) after it was scheduled and for
///   at most [`MAX_MEETING_HOURS`](crate::MAX_MEETING_HOURS), even when it was scheduled before these limits), or
///   [`UNTOUCHED_DAYS`](crate::UNTOUCHED_DAYS) after anything last happened to it without a planned time. Before that,
///   nobody can join it or arrive as a guest any more.
/// - One that started ends as [`EndScheduled`] would, should that job have been lost.
/// - A huddle or a call ends [`HUDDLE_OR_CALL_HOURS`](crate::HUDDLE_OR_CALL_HOURS) after it began, and its room
///   closes with whoever is still in it.
/// - A huddle or a call ends with its room before that. Its room may have closed without the package hearing it, as
///   when the media server's webhook got lost: the media server is asked once a run which of their rooms are open, for
///   those nobody joined or was invited to for [`ROOM_ASKED_AFTER_MINUTES`]. While it can't answer, none ends, and the
///   error is reported without the rooms.
#[derive(Clone, Debug, Default, Queueable)]
#[non_exhaustive]
pub struct SweepMeetings;

#[job(name = "meetings.sweep_meetings", tries = 1)]
impl SweepMeetings {
    async fn handle(self, media: Inject<Media>) -> laravel::Result<()> {
        end_over().await?;
        end_rooms_closed(&media).await
    }
}

/// Ends the meetings whose time is over.
async fn end_over() -> laravel::Result<()> {
    let now = now()?;
    let scheduled_over = col("kind").eq(MeetingKind::Scheduled)
        & (col("started_at").is_not_null()
            | col("starts_at").lt(now)
            | col("ends_at").lt(now)
            | col("created_at").lt(now.minus(MAX_MONTHS_AHEAD.months()))
            | col("last_activity_at").lt(now - (UNTOUCHED_DAYS * 24).hours()));
    let run_out = col("kind").is_in([MeetingKind::Instant, MeetingKind::Call])
        & col("created_at").lt(now - HUDDLE_OR_CALL_HOURS.hours());
    let mut after = MeetingId::new(0);
    loop {
        let meetings: Vec<MeetingRow> = db::table("meetings")
            .filter(col("ended_at").is_null())
            .filter(scheduled_over.clone() | run_out.clone())
            .filter(col("id").gt(after))
            .order_by(col("id").asc())
            .limit(SWEPT_AT_ONCE)
            .get()
            .await?;
        let Some(last) = meetings.last() else {
            return Ok(());
        };
        after = last.id;
        for meeting in meetings
            .iter()
            .filter(|meeting| meeting.over_at().is_some_and(|over| over <= now))
        {
            let id = meeting.id;
            db::transaction_with_attempts(ATTEMPTS, async move |_| {
                let Some(meeting) = locked_if_there(id).await? else {
                    return Ok(());
                };
                if meeting.ended_at.is_some() {
                    return Ok(());
                }
                match (meeting.misses_at(), meeting.over_at()) {
                    (Some(missed), _) if missed <= now => end_now(&meeting, Ending::Missed(missed)).await,
                    (None, Some(over)) if over <= now => end_now(&meeting, Ending::TimeOver).await,
                    _ => Ok(()),
                }
            })
            .await?;
        }
    }
}

/// Ends the huddles and calls whose rooms closed.
async fn end_rooms_closed(media: &Media) -> laravel::Result<()> {
    let quiet_since = now()? - ROOM_ASKED_AFTER_MINUTES.minutes();
    let meetings: Vec<MeetingRow> = db::table("meetings")
        .filter(col("ended_at").is_null())
        .filter(col("kind").is_in([MeetingKind::Instant, MeetingKind::Call]))
        .filter(col("last_activity_at").lt(quiet_since))
        .order_by(col("id").asc())
        .get()
        .await?;
    if meetings.is_empty() {
        return Ok(());
    }
    let rooms: Vec<RoomName> = meetings.iter().map(MeetingRow::room).collect();
    let Some(open) = open_rooms(media, &rooms).await else {
        return Ok(());
    };
    for meeting in meetings.iter().filter(|meeting| !open.contains(&meeting.room())) {
        let (id, media) = (meeting.id, media.clone());
        db::transaction_with_attempts(ATTEMPTS, async move |_| {
            let Some(meeting) = locked_if_there(id).await? else {
                return Ok(());
            };
            // Someone who joined since the question opens the room once their join committed, which may be after the
            // question below: the join counts, not the room.
            if meeting.ended_at.is_some() || meeting.last_activity_at >= quiet_since {
                return Ok(());
            }
            let room = meeting.room();
            match open_rooms(&media, std::slice::from_ref(&room)).await {
                Some(open) if !open.contains(&room) => end_now(&meeting, Ending::RoomClosed).await,
                _ => Ok(()),
            }
        })
        .await?;
    }
    Ok(())
}

/// Which of `rooms` the media server says are open; nothing, and the error reported, when it can't say.
async fn open_rooms(media: &Media, rooms: &[RoomName]) -> Option<Vec<RoomName>> {
    match media.open_rooms(rooms).await {
        Ok(open) => Some(open),
        Err(error) => {
            laravel::report(laravel::Error::msg(format!(
                "the media server can't say which rooms of meetings are open, so none ended: {error}"
            )));
            None
        }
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
