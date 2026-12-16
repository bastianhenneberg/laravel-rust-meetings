//! What the media server reports: who came into a room and who left, and that a room closed.

use laravel::db::{self, col, values};

use crate::attending::{Ending, end_now};
use crate::events::{AttendeeJoined, AttendeeLeft};
use crate::locking::{ATTEMPTS, locked, now};
use crate::media::{MediaEvent, RoomName};
use crate::rows::is_member;
use crate::{Attendee, MeetingId};

/// Keeps what the media server reported. A report of a room the package doesn't know, or of someone it doesn't know
/// in it, changes nothing; a report that comes twice changes nothing the second time.
pub(crate) async fn keep(event: MediaEvent) -> laravel::Result<()> {
    match event {
        MediaEvent::Joined { room, identity } => presence(&room, &identity, Presence::Came).await,
        MediaEvent::Left { room, identity } => presence(&room, &identity, Presence::Went).await,
        MediaEvent::Finished { room } => finished(&room).await,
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
        locked(id).await?;
        let now = now()?;
        let rows = match attendee {
            Attendee::Member(member) => db::table("meeting_participants")
                .filter(col("meeting_id").eq(id))
                .filter(is_member(member, "member")?),
            Attendee::Guest(guest) => db::table("meeting_guests")
                .filter(col("meeting_id").eq(id))
                .filter(col("id").eq(guest)),
        };
        let changed = match presence {
            Presence::Came => {
                rows.clone()
                    .filter(col("joined_at").is_null())
                    .update(values! { joined_at: now })
                    .await?;
                rows.filter(col("is_present").eq(false))
                    .update(values! { is_present: true })
                    .await?
            }
            Presence::Went => {
                rows.filter(col("is_present").eq(true))
                    .update(values! { is_present: false, left_at: now })
                    .await?
            }
        };
        if changed == 0 {
            return Ok(());
        }
        match presence {
            Presence::Came => {
                AttendeeJoined {
                    meeting_id: id,
                    attendee,
                }
                .dispatch()
                .await
            }
            Presence::Went => {
                AttendeeLeft {
                    meeting_id: id,
                    attendee,
                }
                .dispatch()
                .await
            }
        }
    })
    .await
}

async fn finished(room: &RoomName) -> laravel::Result<()> {
    let Some(id) = meeting_of(room).await? else {
        return Ok(());
    };
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        db::table("meeting_participants")
            .filter(col("meeting_id").eq(id))
            .update(values! { is_present: false })
            .await?;
        db::table("meeting_guests")
            .filter(col("meeting_id").eq(id))
            .update(values! { is_present: false })
            .await?;
        if meeting.ended_at.is_some() {
            return Ok(());
        }
        end_now(&meeting, Ending::RoomClosed).await
    })
    .await
}
