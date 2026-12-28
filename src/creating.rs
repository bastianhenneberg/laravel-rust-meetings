//! Starting a huddle in a conversation, scheduling a meeting, and calling someone.

use laravel::db::{self, Values, col, values};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Context, ConversationId, Member, Title};
use serde::Serialize;

use crate::application::Application;
use crate::events::MeetingCreated;
use crate::jobs::MarkMissed;
use crate::locking::{ATTEMPTS, lock_on_sqlite, now};
use crate::media::{Media, RoomName};
use crate::messages::{
    CALL_TO_ONESELF, ENDS_BEFORE_START, LASTS_TOO_LONG, RECORDING_NOT_SET_UP, STARTS_TOO_LATE, TOO_MANY_INVITED,
};
use crate::refused::invalid;
use crate::rows::{MeetingRow, columns_of};
use crate::{CallState, Meeting, MeetingId, MeetingKind, Role};

/// The most people and agents invited in one call.
pub const MAX_INVITED_AT_ONCE: usize = 100;

/// The most members of a conversation who hear at once that a huddle started there; a larger conversation shows it the
/// next time its members look.
pub const HUDDLE_ANNOUNCED_TO_AT_MOST: usize = 200;

/// How long a call rings before it is missed.
pub const RING_SECONDS: i64 = 45;

/// How far ahead a meeting can be scheduled: it starts at most this many months from when it is scheduled.
pub const MAX_MONTHS_AHEAD: i64 = 12;

/// How long a scheduled meeting lasts at most: it ends at most this many hours after its planned start.
pub const MAX_MEETING_HOURS: i64 = 24;

/// A meeting to schedule: its title, its time, whom it invites, and what it belongs to.
///
/// ```
/// use laravel_rust_chat::{Context, Member, Title};
/// use laravel_rust_meetings::NewMeeting;
///
/// let review = NewMeeting::titled(Title::parse("Sprint review")?)
///     .with_members([Member::Person(2), Member::Agent(1)])
///     .of(Context::new("project", 12)?)
///     .letting_guests_in();
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct NewMeeting {
    title: Title,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
    members: Vec<Member>,
    context: Option<Context>,
    allows_guests: bool,
    allows_recording: bool,
}

impl NewMeeting {
    /// A meeting called `title`, without a time, participants besides its creator, or guests.
    pub const fn titled(title: Title) -> Self {
        Self {
            title,
            starts_at: None,
            ends_at: None,
            members: Vec::new(),
            context: None,
            allows_guests: false,
            allows_recording: false,
        }
    }

    /// The meeting planned from `starts_at`, until `ends_at` if given.
    pub const fn at(mut self, starts_at: Timestamp, ends_at: Option<Timestamp>) -> Self {
        self.starts_at = Some(starts_at);
        self.ends_at = ends_at;
        self
    }

    /// The meeting with `members` invited besides its creator, who hosts it.
    pub fn with_members(mut self, members: impl IntoIterator<Item = Member>) -> Self {
        self.members.extend(members);
        self
    }

    /// The meeting belonging to `context`, a record of the application such as a project.
    pub fn of(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    /// The meeting with guest links, which its hosts hand out.
    pub const fn letting_guests_in(mut self) -> Self {
        self.allows_guests = true;
        self
    }

    /// The meeting with recordings, which its hosts start and stop; each attendee is recorded only with their own
    /// consent.
    pub const fn allowing_recording(mut self) -> Self {
        self.allows_recording = true;
        self
    }
}

/// A huddle, as starting one answers: the one that runs in the conversation, and whether it was started now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Started {
    /// The huddle.
    pub meeting: Meeting,
    /// Whether it started now; it ran already otherwise, and the member who started it takes part.
    pub is_new: bool,
}

/// Schedules `meeting`, which `by` hosts. Whom `by` may invite is the application's to say; the routes and the tools
/// ask its [`MeetingDirectory`](crate::MeetingDirectory).
///
/// # Errors
///
/// - A validation error (`422`) under `starts_at` for a start more than [`MAX_MONTHS_AHEAD`] from now, under `ends_at`
///   for an end before the start or more than [`MAX_MEETING_HOURS`] after it, under `members` for more than
///   [`MAX_INVITED_AT_ONCE`] members, or under `allows_recording` for a recording the media server isn't set up for.
/// - The database's error.
pub async fn schedule(by: Member, meeting: NewMeeting) -> laravel::Result<Meeting> {
    if let Some(starts_at) = meeting.starts_at
        && starts_at > laravel::now().timestamp().plus(MAX_MONTHS_AHEAD.months())
    {
        return Err(invalid("starts_at", STARTS_TOO_LATE));
    }
    if let (Some(starts_at), Some(ends_at)) = (meeting.starts_at, meeting.ends_at) {
        if ends_at <= starts_at {
            return Err(invalid("ends_at", ENDS_BEFORE_START));
        }
        if ends_at > starts_at + MAX_MEETING_HOURS.hours() {
            return Err(invalid("ends_at", LASTS_TOO_LONG));
        }
    }
    if meeting.allows_recording && !laravel::resolve::<Media>().await?.can_record() {
        return Err(invalid("allows_recording", RECORDING_NOT_SET_UP));
    }
    let members = others(by, &meeting.members, "members")?;
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let now = now()?;
        let mut row = meeting_row(MeetingKind::Scheduled, by, now)?
            .set("title", meeting.title.as_str())
            .set("starts_at", meeting.starts_at)
            .set("ends_at", meeting.ends_at)
            .set("allows_guests", meeting.allows_guests)
            .set("allows_recording", meeting.allows_recording);
        if let Some(context) = &meeting.context {
            row = row.set("context_kind", context.kind()).set("context_id", context.id());
        }
        let id = MeetingId::new(db::table("meetings").insert_get_id(row, "id").await?);
        add_participant(id, by, Role::Host, None, now).await?;
        for member in &members {
            add_participant(id, *member, Role::Member, None, now).await?;
        }
        crate::conversation::open(id, by, &members, &meeting.title).await?;
        created(id, by, members).await
    }))
    .await
}

/// Starts a huddle in `conversation` of the chat, as `by`, a member of it, who hosts it; the conversation's members
/// hear of it, up to [`HUDDLE_ANNOUNCED_TO_AT_MOST`] of them, and take part once they join.
///
/// When one runs there already, `by` takes part in that one: a conversation has one running huddle, however many
/// start one at the same time.
///
/// # Errors
///
/// - `404` when the conversation isn't there or `by` isn't a member of it.
/// - The database's error.
pub async fn start_huddle(conversation: ConversationId, by: Member) -> laravel::Result<Started> {
    let present = laravel_rust_chat::conversation(conversation, by).await?;
    let mut others: Vec<Member> = present.members.into_iter().filter(|member| *member != by).collect();
    if others.len() > HUDDLE_ANNOUNCED_TO_AT_MOST {
        others.clear();
    }
    let allows_recording = are_recordable().await?;
    let running = db::transaction_with_attempts(ATTEMPTS, async move |_| {
        lock_conversation(conversation).await?;
        if let Some(id) = running_in(conversation).await? {
            return Ok(Running::Existing(id));
        }
        let now = now()?;
        let row = meeting_row(MeetingKind::Instant, by, now)?
            .set("conversation_id", conversation)
            .set("running_key", conversation)
            .set("allows_recording", allows_recording);
        let id = MeetingId::new(db::table("meetings").insert_get_id(row, "id").await?);
        add_participant(id, by, Role::Host, None, now).await?;
        Ok(Running::New(Box::new(Started {
            meeting: created(id, by, others.clone()).await?,
            is_new: true,
        })))
    })
    .await?;
    match running {
        Running::New(started) => Ok(*started),
        Running::Existing(id) => Ok(Started {
            meeting: crate::attending::take_part_in_huddle(id, by).await?,
            is_new: false,
        }),
    }
}

/// A huddle found running, or one started now.
enum Running {
    New(Box<Started>),
    Existing(MeetingId),
}

/// Locks `conversation`'s row of the chat before anything in the transaction reads, so that two members who start a
/// huddle there at once take turns and the second finds the first's. On SQLite, which has no row locks, a write that
/// changes nothing takes the database's lock first.
async fn lock_conversation(conversation: ConversationId) -> laravel::Result<()> {
    lock_on_sqlite(MeetingId::new(0)).await?;
    db::table("chat_conversations")
        .filter(col("id").eq(conversation))
        .lock_for_update()
        .value::<i64>("id")
        .await?
        .or_abort(404)
        .map(drop)
}

/// The huddle that runs in `conversation`, when one does.
async fn running_in(conversation: ConversationId) -> laravel::Result<Option<MeetingId>> {
    db::table("meetings")
        .filter(col("running_key").eq(conversation))
        .value::<MeetingId>("id")
        .await
}

/// Calls `callee`, as `by`: the call rings for [`RING_SECONDS`], and is missed when nobody answers. Whom `by` may call
/// is the application's to say; the routes and the tools ask its [`MeetingDirectory`](crate::MeetingDirectory).
///
/// # Errors
///
/// - A validation error (`422`) under `member` for a call to oneself.
/// - The database's error.
pub async fn call(by: Member, callee: Member) -> laravel::Result<Meeting> {
    if callee == by {
        return Err(invalid("member", CALL_TO_ONESELF));
    }
    let allows_recording = are_recordable().await?;
    db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let now = now()?;
        let row = meeting_row(MeetingKind::Call, by, now)?.set("allows_recording", allows_recording);
        let id = MeetingId::new(db::table("meetings").insert_get_id(row, "id").await?);
        add_participant(id, by, Role::Host, Some(CallState::Accepted), now).await?;
        add_participant(id, callee, Role::Member, Some(CallState::Ringing), now).await?;
        MarkMissed::of(id).dispatch().delay(RING_SECONDS.seconds()).await?;
        created(id, by, vec![callee]).await
    })
    .await
}

/// Whether calls and huddles that start now may be recorded: the application lets them be, and the media server can.
async fn are_recordable() -> laravel::Result<bool> {
    Ok(laravel::resolve::<Application>().await?.records_calls_and_huddles()
        && laravel::resolve::<Media>().await?.can_record())
}

/// The members of `members` but `by`, each once; a validation error under `field` for too many.
pub(crate) fn others(by: Member, members: &[Member], field: &str) -> laravel::Result<Vec<Member>> {
    let mut others: Vec<Member> = Vec::with_capacity(members.len());
    for member in members {
        if *member != by && !others.contains(member) {
            others.push(*member);
        }
    }
    if others.len() > MAX_INVITED_AT_ONCE {
        return Err(invalid(field, TOO_MANY_INVITED));
    }
    Ok(others)
}

/// The row of a new meeting of `kind`, created by `by`, with a room of its own.
fn meeting_row(kind: MeetingKind, by: Member, now: Timestamp) -> laravel::Result<Values> {
    let (by_kind, by_id) = columns_of(by)?;
    Ok(values! {
        kind: kind,
        room_name: RoomName::random()?.as_str(),
        created_by_kind: by_kind,
        created_by_id: by_id,
        created_at: now,
        updated_at: now,
        last_activity_at: now,
    })
}

/// Adds `member` to the meeting `id` with `role`.
pub(crate) async fn add_participant(
    id: MeetingId,
    member: Member,
    role: Role,
    call_state: Option<CallState>,
    now: Timestamp,
) -> laravel::Result<()> {
    let (kind, member_id) = columns_of(member)?;
    db::table("meeting_participants")
        .insert(values! {
            meeting_id: id,
            member_kind: kind,
            member_id: member_id,
            role: role,
            call_state: call_state,
            invited_at: now,
        })
        .await?;
    Ok(())
}

/// The meeting `id` as it was created, announced to `recipients`.
async fn created(id: MeetingId, by: Member, recipients: Vec<Member>) -> laravel::Result<Meeting> {
    let meeting = db::table("meetings")
        .filter(col("id").eq(id))
        .first::<MeetingRow>()
        .await?
        .or_abort(404)?
        .into_meeting()?;
    let by_profile = if recipients.is_empty() {
        None
    } else {
        laravel_rust_chat::profiled(&[by]).await?.into_iter().next()
    };
    MeetingCreated {
        meeting: meeting.clone(),
        by,
        by_profile,
        recipients,
    }
    .dispatch()
    .await?;
    Ok(meeting)
}
