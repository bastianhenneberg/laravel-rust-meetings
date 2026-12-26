//! Forgetting a member whose account is gone: they leave every meeting, and their consents go with them.

use laravel::db::{self, col, values};
use laravel::queue::{self, Queueable, job};
use laravel_rust_chat::Member;

use crate::attending::{Ending, end_now, hosts_of, leaves_nobody_to_call, members_of, participant, take_out};
use crate::consents;
use crate::events::{HostReplaced, MeetingDeleted};
use crate::locking::{ATTEMPTS, locked_if_there};
use crate::rows::{MeetingRow, is_member};
use crate::{MeetingId, PruneMeetings, PruneRecordings, PruneTranscripts, Role};

/// Forgets a member whose account the application deleted, in every meeting: for wherever it deletes one, in the same
/// transaction.
///
/// ```ignore
/// ForgetMember::new(Member::Person(user.id)).dispatch().await?;
/// ```
///
/// - Every consent they gave counts as withdrawn: their tracks stop, none starts again, and all that was recorded of
///   them is marked as withdrawn, in meetings that are over, too.
/// - They leave every meeting, and the media server takes them out of a room they are in. When they were the last host
///   of a meeting that isn't over, the person invited first takes over ([`HostReplaced`]); an agent only where no
///   person is left.
/// - A meeting nobody is left in ends, one they created and had left open before included, and so does a call with one
///   person left. It is deleted with its guests ([`MeetingDeleted`]). One that was recorded goes with its recordings,
///   their files and its transcripts, too: nobody who took part is left. That is up to the prunes, which this job
///   starts at once ([`PruneRecordings`], [`PruneTranscripts`], [`PruneMeetings`]); a track the media server still
///   writes, or one that still waits to be written down, holds them up until a later daily prune.
///
/// In each meeting the consents go first and by themselves: whatever fails afterwards, such as a listener of the
/// application, they are recorded no more.
/// Running it again changes nothing more, and finishes what a run that failed left.
#[derive(Debug, Queueable)]
pub struct ForgetMember {
    member: Member,
}

impl ForgetMember {
    /// The job that forgets `member`.
    #[must_use]
    pub const fn new(member: Member) -> Self {
        Self { member }
    }

    /// Whom it forgets.
    #[must_use]
    pub const fn member(&self) -> Member {
        self.member
    }
}

#[job(name = "meetings.forget_member", tries = 5, backoff = [5.seconds(), 30.seconds(), 2.minutes()])]
impl ForgetMember {
    async fn handle(self) -> laravel::Result<()> {
        let mut result = crate::settings::forget(self.member).await;
        let mut abandoned_records = false;
        for id in meetings_with(self.member).await? {
            let withdrawn = withdraw_in(id, self.member).await;
            let left = leave(id, self.member).await;
            abandoned_records |= matches!(left, Ok(Left::KeepingRecords));
            // One meeting that fails keeps none of the others recording them.
            result = result.and(withdrawn).and(left.map(drop));
        }
        if abandoned_records {
            queue::chain((
                PruneRecordings::default(),
                PruneTranscripts::default(),
                PruneMeetings::default(),
            ))
            .await?;
        }
        result
    }
}

/// The meetings `member` takes part in, gave a consent in or left open for nobody, the newest first: they may be in
/// its room now.
async fn meetings_with(member: Member) -> laravel::Result<Vec<MeetingId>> {
    let mut ids: Vec<MeetingId> = db::table("meeting_participants")
        .filter(is_member(member, "member")?)
        .pluck("meeting_id")
        .await?;
    ids.extend(left_open_by(member).await?);
    ids.extend(consents::meetings_consented_in(member).await?);
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    Ok(ids)
}

/// The meetings `member` created that haven't ended and that nobody takes part in: they left them open, as the last
/// one.
async fn left_open_by(member: Member) -> laravel::Result<Vec<MeetingId>> {
    db::table("meetings")
        .filter(is_member(member, "created_by")?)
        .filter(col("ended_at").is_null())
        .filter(col("id").is_not_in(db::table("meeting_participants").select(["meeting_id"])))
        .pluck("id")
        .await
}

async fn withdraw_in(id: MeetingId, member: Member) -> laravel::Result<()> {
    Box::pin(db::transaction_with_attempts(
        ATTEMPTS,
        async move |_| match locked_if_there(id).await? {
            Some(meeting) => consents::withdraw_all(&meeting, member).await,
            None => Ok(()),
        },
    ))
    .await
}

/// What became of a meeting after a member left it.
enum Left {
    /// Someone still takes part in it, or it is gone.
    Done,
    /// Nobody takes part in it any more, and a recording or a transcript of it is still kept.
    KeepingRecords,
}

async fn leave(id: MeetingId, member: Member) -> laravel::Result<Left> {
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let Some(meeting) = locked_if_there(id).await? else {
            return Ok(Left::Done);
        };
        // A consent given between the withdrawal and this lock would outlive the account.
        consents::withdraw_all(&meeting, member).await?;
        if let Some(place) = participant(id, member).await? {
            if meeting.ended_at.is_none() {
                take_out(&meeting, &place, member).await?;
            } else {
                // Nobody is in its room, and nobody needs to hear of it.
                db::table("meeting_participants")
                    .filter(col("id").eq(place.id))
                    .delete()
                    .await?;
            }
        }
        go_on_without(&meeting, member).await
    }))
    .await
}

/// Gives `meeting` a host again after `gone` left it, or ends it when that leaves nobody to meet, and deletes it once
/// nobody is left and nothing of it is kept.
async fn go_on_without(meeting: &MeetingRow, gone: Member) -> laravel::Result<Left> {
    let left = members_of(meeting.id).await?;
    if meeting.ended_at.is_none() {
        if left.is_empty() || leaves_nobody_to_call(meeting, &left) {
            end_now(meeting, Ending::By(gone)).await?;
        } else if hosts_of(meeting.id).await?.is_empty() {
            let person = left.iter().find(|member| matches!(member, Member::Person(_)));
            let heir = *person.unwrap_or(&left[0]);
            db::table("meeting_participants")
                .filter(col("meeting_id").eq(meeting.id))
                .filter(is_member(heir, "member")?)
                .update(values! { role: Role::Host })
                .await?;
            HostReplaced {
                meeting_id: meeting.id,
                before: gone,
                after: heir,
            }
            .dispatch()
            .await?;
        }
    }
    if !left.is_empty() {
        return Ok(Left::Done);
    }
    let recordings = db::table("meeting_recordings").filter(col("meeting_id").eq(meeting.id));
    let transcripts = db::table("meeting_transcripts").filter(col("meeting_id").eq(meeting.id));
    if recordings.exists().await? || transcripts.exists().await? {
        return Ok(Left::KeepingRecords);
    }
    db::table("meetings").filter(col("id").eq(meeting.id)).delete().await?;
    MeetingDeleted {
        meeting_id: meeting.id,
        expired: false,
    }
    .dispatch()
    .await?;
    Ok(Left::Done)
}
