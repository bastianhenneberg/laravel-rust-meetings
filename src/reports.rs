//! What the media server reports: who came into a room and who left, who turned a microphone on, what it records, and
//! that a room closed.

use laravel::db::{self, col, values};

use crate::attending::{Ending, end_now, nobody_present, participant};
use crate::events::{AttendeeJoined, AttendeeLeft};
use crate::jobs::TellMediaServer;
use crate::locking::{ATTEMPTS, locked, now};
use crate::media::{MediaEvent, RoomName};
use crate::rechecking::admitted;
use crate::recordings;
use crate::rows::{GuestRow, MeetingRow, is_member};
use crate::{Attendee, GuestState, MeetingId, MeetingKind};

/// Keeps what the media server reported. A report of a room the package doesn't know changes nothing; a report that
/// comes twice changes nothing the second time.
///
/// Someone who joins a room without a place in its meeting, taken out, turned away or never let in, or who may not be
/// in meetings any more, comes with a token they got before; the media server is told to take them out again. Someone who joins the room of a
/// meeting that ended has opened it anew; the media server is told to close it.
pub(crate) async fn keep(event: MediaEvent) -> laravel::Result<()> {
    match event {
        MediaEvent::Joined { room, identity } => presence(&room, &identity, Presence::Came).await,
        MediaEvent::Left { room, identity } => presence(&room, &identity, Presence::Went).await,
        MediaEvent::Finished { room } => finished(&room).await,
        MediaEvent::MicrophoneOn { room } => match meeting_of(&room).await? {
            Some(id) => recordings::sync_if_running(id).await,
            None => Ok(()),
        },
        MediaEvent::Captured { room, capture, state } => match meeting_of(&room).await? {
            Some(id) => recordings::captured(id, capture, state).await,
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Came,
    Went,
}

/// The meeting of `room`, when there is one.
async fn meeting_of(room: &RoomName) -> laravel::Result<Option<MeetingId>> {
    db::table("meetings")
        .filter(col("room_name").eq(room.as_str()))
        .value::<MeetingId>("id")
        .await
}

async fn presence(room: &RoomName, identity: &str, presence: Presence) -> laravel::Result<()> {
    let (Some(id), Ok(attendee)) = (meeting_of(room).await?, identity.parse::<Attendee>()) else {
        return Ok(());
    };
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        if presence == Presence::Came {
            if meeting.ended_at.is_some() {
                return TellMediaServer::close(meeting.room()).dispatch().await.map(drop);
            }
            if !may_be_in(&meeting, attendee).await? {
                return TellMediaServer::remove(meeting.room(), attendee)
                    .dispatch()
                    .await
                    .map(drop);
            }
        }
        match presence {
            Presence::Came => came(id, attendee).await,
            Presence::Went => went(id, attendee).await,
        }
    })
    .await
}

/// Keeps that `attendee` came into the room of the meeting `id`, whose row the caller locked.
async fn came(id: MeetingId, attendee: Attendee) -> laravel::Result<()> {
    let place = place_of(id, attendee)?;
    place
        .clone()
        .filter(col("joined_at").is_null())
        .update(values! { joined_at: now()? })
        .await?;
    let changed = place
        .filter(col("is_present").eq(false))
        .update(values! { is_present: true })
        .await?;
    if changed == 0 {
        return Ok(());
    }
    if let Attendee::Member(member) = attendee {
        recordings::came_while_recorded(id, member).await?;
    }
    AttendeeJoined {
        meeting_id: id,
        attendee,
    }
    .dispatch()
    .await?;
    // A room that closed and opened anew forgot that the meeting is recorded.
    recordings::sync_if_running(id).await
}

/// Keeps that `attendee` left the room of the meeting `id`, whose row the caller locked, unless they had already.
pub(crate) async fn went(id: MeetingId, attendee: Attendee) -> laravel::Result<()> {
    let changed = place_of(id, attendee)?
        .filter(col("is_present").eq(true))
        .update(values! { is_present: false, left_at: now()? })
        .await?;
    if changed == 0 {
        return Ok(());
    }
    AttendeeLeft {
        meeting_id: id,
        attendee,
    }
    .dispatch()
    .await
}

/// The row of `attendee`'s place in the meeting `id`.
fn place_of(id: MeetingId, attendee: Attendee) -> laravel::Result<db::Builder> {
    Ok(match attendee {
        Attendee::Member(member) => db::table("meeting_participants")
            .filter(col("meeting_id").eq(id))
            .filter(is_member(member, "member")?),
        Attendee::Guest(guest) => db::table("meeting_guests")
            .filter(col("meeting_id").eq(id))
            .filter(col("id").eq(guest)),
    })
}

/// Whether `attendee` has a place in the room of `meeting`: a participant who may be in meetings, or a guest a host let
/// in and didn't turn away. A call they declined or missed has ended, and its room is closed instead.
async fn may_be_in(meeting: &MeetingRow, attendee: Attendee) -> laravel::Result<bool> {
    let now = now()?;
    Ok(match attendee {
        Attendee::Member(member) => {
            participant(meeting.id, member).await?.is_some() && !admitted(&[member]).await?.is_empty()
        }
        Attendee::Guest(guest) => db::table("meeting_guests")
            .filter(col("meeting_id").eq(meeting.id))
            .filter(col("id").eq(guest))
            .first::<GuestRow>()
            .await?
            .is_some_and(|row| row.state(meeting, now) == GuestState::Admitted),
    })
}

async fn finished(room: &RoomName) -> laravel::Result<()> {
    let Some(id) = meeting_of(room).await? else {
        return Ok(());
    };
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        nobody_present(id, now()?).await?;
        if meeting.ended_at.is_some() {
            return Ok(());
        }
        if meeting.kind == MeetingKind::Scheduled {
            return recordings::end_running(id, None).await;
        }
        end_now(&meeting, Ending::RoomClosed).await
    })
    .await
}
