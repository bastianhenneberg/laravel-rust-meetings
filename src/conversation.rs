//! The chat of a meeting: a group of the chat with its participants, which follows them as they are invited or taken
//! out, and stays when the meeting ends. A scheduled meeting opens it when it is scheduled; a call only with its first
//! message, so that calls nobody wrote in leave no empty groups behind. A huddle has the conversation it runs in.

use laravel::db::{self, col, values};
use laravel::prelude::*;
use laravel_rust_chat::{Body, ConversationId, Member, NewGroup, NewMessage, Sent, Title};

use crate::MeetingId;
use crate::attending::{members_of, participant};
use crate::events::ChatOpened;
use crate::locking::{ATTEMPTS, locked, still_running};
use crate::rows::{MeetingRow, is_member};

/// The longest title a group of the chat takes.
const MAX_TITLE_CHARS: usize = 120;

/// Opens the meeting `id`'s group titled `title`, owned by `by`, with `members` besides them.
pub(crate) async fn open(
    id: MeetingId,
    by: Member,
    members: &[Member],
    title: &Title,
) -> laravel::Result<ConversationId> {
    let group = NewGroup::new()
        .with_members(members.iter().copied())
        .titled(title.clone());
    let conversation = laravel_rust_chat::create_group(by, group).await?;
    db::table("meetings")
        .filter(col("id").eq(id))
        .update(values! { conversation_id: conversation.id })
        .await?;
    Ok(conversation.id)
}

/// Sends `body` to the chat of the meeting `id`, as `by`, who takes part in it.
///
/// A call has no chat until its first message: that opens a group of its participants, titled with their names and
/// owned by whoever wrote it, and tells the others with [`ChatOpened`].
///
/// # Errors
///
/// - `404` when the meeting isn't there, `by` doesn't take part in it or left its chat.
/// - [`NotNow`](crate::NotNow) (`409`) once it ended.
/// - The chat's validation errors (`422`) under `body`, such as for a mention of someone who isn't in the chat.
/// - The database's error.
pub async fn send_message(id: MeetingId, by: Member, body: Body) -> laravel::Result<Sent> {
    // The chat's sending is a large future: boxed here, it doesn't grow the future of every route and tool around it.
    Box::pin(db::transaction_with_attempts(ATTEMPTS, async move |_| {
        let meeting = locked(id).await?;
        participant(id, by).await?.or_abort(404)?;
        still_running(&meeting)?;
        let conversation = match meeting.conversation_id {
            Some(conversation) => conversation,
            None => open_at_first_message(&meeting, by).await?,
        };
        laravel_rust_chat::send(conversation, by, NewMessage::text(body.clone())).await
    }))
    .await
}

async fn open_at_first_message(meeting: &MeetingRow, by: Member) -> laravel::Result<ConversationId> {
    let members = members_of(meeting.id).await?;
    let others: Vec<Member> = members.iter().copied().filter(|member| *member != by).collect();
    let conversation = open(meeting.id, by, &others, &title_of(&members).await?).await?;
    ChatOpened {
        meeting_id: meeting.id,
        conversation_id: conversation,
        by,
        recipients: others,
    }
    .dispatch()
    .await?;
    Ok(conversation)
}

/// The names of `members`, as the application shows them, cut to what a title takes.
async fn title_of(members: &[Member]) -> laravel::Result<Title> {
    let names: Vec<String> = laravel_rust_chat::profiled(members)
        .await?
        .iter()
        .map(|profiled| profiled.profile().name.clone())
        .collect();
    let names = names.join(", ");
    let title = if names.chars().count() > MAX_TITLE_CHARS {
        format!("{}…", names.chars().take(MAX_TITLE_CHARS - 1).collect::<String>())
    } else {
        names
    };
    Title::parse(&title).map_err(|error| laravel::Error::msg(error.message()))
}

/// Adds `added`, who were invited by `by`, a host, to the meeting's group. Nothing changes while `by` isn't in it.
pub(crate) async fn invited(conversation: ConversationId, by: Member, added: &[Member]) -> laravel::Result<()> {
    if added.is_empty() || !is_in(conversation, by).await? {
        return Ok(());
    }
    laravel_rust_chat::add_members_as_moderator(conversation, by, added.iter().copied()).await
}

/// Takes `member` out of the meeting's group, as `by`: themselves, who left, or a host. Nothing changes while one of
/// them isn't in it.
pub(crate) async fn removed(conversation: ConversationId, by: Member, member: Member) -> laravel::Result<()> {
    if !is_in(conversation, member).await? {
        return Ok(());
    }
    if by == member {
        return laravel_rust_chat::remove_member(conversation, member, member).await;
    }
    if !is_in(conversation, by).await? {
        return Ok(());
    }
    laravel_rust_chat::remove_member_as_moderator(conversation, by, member).await
}

async fn is_in(conversation: ConversationId, member: Member) -> laravel::Result<bool> {
    db::table("chat_members")
        .filter(col("conversation_id").eq(conversation))
        .filter(is_member(member, "member")?)
        .filter(col("left_at").is_null())
        .exists()
        .await
}
