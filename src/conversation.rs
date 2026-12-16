//! The chat of a scheduled meeting or a call: a group of the chat with its participants, which follows them as they are
//! invited or taken out, and stays when the meeting ends. A huddle has the conversation it runs in.

use laravel::db::{self, col, values};
use laravel_rust_chat::{ConversationId, Member, NewGroup, Title};

use crate::MeetingId;
use crate::rows::is_member;

/// Opens the meeting `id`'s group, owned by `by`, who created the meeting, with `members` and `title`.
pub(crate) async fn open(id: MeetingId, by: Member, members: &[Member], title: Option<&Title>) -> laravel::Result<()> {
    let mut group = NewGroup::new().with_members(members.iter().copied());
    if let Some(title) = title {
        group = group.titled(title.clone());
    }
    let conversation = laravel_rust_chat::create_group(by, group).await?;
    db::table("meetings")
        .filter(col("id").eq(id))
        .update(values! { conversation_id: conversation.id })
        .await?;
    Ok(())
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
