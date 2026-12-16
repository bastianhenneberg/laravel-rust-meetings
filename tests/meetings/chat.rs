//! The chat of a meeting: a group of its participants for a scheduled meeting or a call, which follows them, and the
//! conversation a huddle runs in, whose members hear of it up to a limit.

use laravel::testing::prelude::*;
use laravel::{broadcast, queue};
use laravel_rust_chat::{Body, ConversationId, ConversationKind, Member, NewGroup, Title, create_group};
use laravel_rust_meetings::{
    ChatOpened, HUDDLE_ANNOUNCED_TO_AT_MOST, MeetingAbility, MeetingAccount, MeetingCreated, NewMeeting, call, end,
    invite, meeting, remove, schedule, send_message, start_huddle,
};
use serde_json::json;

use crate::common::count;
use crate::web::{self, ASSISTANT, User, send};

/// The members of `conversation` who are in it now, ordered.
async fn members_of(conversation: ConversationId, viewer: Member) -> laravel::Result<Vec<Member>> {
    let mut members = laravel_rust_chat::conversation(conversation, viewer).await?.members;
    members.sort_unstable();
    Ok(members)
}

#[laravel::test(app = web::create_app)]
async fn a_scheduled_meeting_opens_a_group_of_its_participants(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;

    let review = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Sprint review")?).with_members([grace.member(), ASSISTANT]),
    )
    .await?;

    let conversation = review.conversation_id.expect("a group of its own");
    let present = laravel_rust_chat::conversation(conversation, ada.member()).await?;
    assert_eq!(present.conversation.kind, ConversationKind::Group);
    assert_eq!(present.conversation.title, Some(Title::parse("Sprint review")?));
    let mut expected = vec![ada.member(), grace.member(), ASSISTANT];
    expected.sort_unstable();
    assert_eq!(members_of(conversation, ada.member()).await?, expected);
    Ok(())
}

// A call nobody wrote in leaves nothing in the chat: its group comes into being with its first message, titled with the
// names of who takes part, and whoever else does hears of it to show the chat beside the videos.
#[laravel::test(app = web::create_app)]
async fn a_call_opens_its_group_with_the_first_message(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for _ in 0..3 {
        let missed = call(ada.member(), grace.member()).await?;
        assert_eq!(missed.conversation_id, None);
        end(missed.id, &ada).await?;
    }
    assert_eq!(count("chat_conversations").await?, 0);

    let placed = call(ada.member(), grace.member()).await?;
    for (author, text) in [(&grace, "Hi!"), (&ada, "Hello")] {
        send(
            &app,
            "POST",
            &format!("/meetings/{}/messages", placed.id),
            Some(author),
            Some(json!({ "body": text })),
        )
        .await
        .assert_created();
    }

    assert_eq!(count("chat_conversations").await?, 1);
    assert_eq!(count("chat_messages").await?, 2);
    let conversation = meeting(placed.id, &ada)
        .await?
        .meeting
        .conversation_id
        .expect("its group");
    let present = laravel_rust_chat::conversation(conversation, ada.member()).await?;
    assert_eq!(present.conversation.kind, ConversationKind::Group);
    assert_eq!(present.conversation.title, Some(Title::parse("Ada, Grace")?));
    let mut expected = vec![ada.member(), grace.member()];
    expected.sort_unstable();
    assert_eq!(members_of(conversation, grace.member()).await?, expected);
    broadcasts.assert_broadcasted_times::<ChatOpened>(1);
    broadcasts.assert_broadcasted_where::<ChatOpened>(|event| {
        event.channels == [format!("private-meetings.members.person.{}", ada.id)]
            && event.payload["conversation_id"] == conversation.get()
    });
    Ok(())
}

// A host who doesn't own the group, as one who may moderate, still brings people in and takes them out; who leaves the
// meeting leaves its chat.
#[laravel::test(app = web::create_app)]
async fn the_group_follows_who_is_invited_taken_out_or_leaves(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let moderator = User::may_do("Mo", &[MeetingAbility::Use, MeetingAbility::Moderate]).await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let review = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Sprint review")?).with_members([moderator.member()]),
    )
    .await?;
    let conversation = review.conversation_id.expect("a group of its own");

    invite(review.id, &moderator, &[grace.member(), alan.member()]).await?;
    let mut expected = vec![ada.member(), moderator.member(), grace.member(), alan.member()];
    expected.sort_unstable();
    assert_eq!(members_of(conversation, ada.member()).await?, expected);

    remove(review.id, &moderator, grace.member()).await?;
    remove(review.id, &alan, alan.member()).await?;
    let mut expected = vec![ada.member(), moderator.member()];
    expected.sort_unstable();
    assert_eq!(members_of(conversation, ada.member()).await?, expected);
    Ok(())
}

// Who left the chat of the meeting on their own leaves the meeting without an error, and a host who left it invites to
// the meeting alone.
#[laravel::test(app = web::create_app)]
async fn the_meeting_changes_when_its_chat_was_left(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let review = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Sprint review")?).with_members([grace.member()]),
    )
    .await?;
    let conversation = review.conversation_id.expect("a group of its own");
    laravel_rust_chat::remove_member(conversation, grace.member(), grace.member()).await?;
    laravel_rust_chat::remove_member(conversation, ada.member(), ada.member()).await?;

    remove(review.id, &grace, grace.member()).await?;
    let invited = invite(review.id, &ada, &[alan.member()]).await?;

    assert_eq!(invited, [alan.member()]);
    let outside = laravel_rust_chat::conversation(conversation, alan.member())
        .await
        .unwrap_err();
    assert_eq!(outside.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_huddle_tells_a_conversation_up_to_the_limit_and_a_larger_one_not(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let others = |count: usize| (1..=i64::try_from(count).unwrap()).map(|id| Member::Person(id + 10_000));
    let at_the_limit = create_group(
        ada.member(),
        NewGroup::new().with_members(others(HUDDLE_ANNOUNCED_TO_AT_MOST)),
    )
    .await?
    .id;
    let larger = create_group(
        ada.member(),
        NewGroup::new().with_members(others(HUDDLE_ANNOUNCED_TO_AT_MOST + 1)),
    )
    .await?
    .id;

    let announced = start_huddle(at_the_limit, ada.member()).await?.meeting.id;
    let quiet = start_huddle(larger, ada.member()).await?.meeting.id;

    broadcasts.assert_broadcasted_where::<MeetingCreated>(|event| {
        event.payload["meeting"]["id"] == announced.get() && event.channels.len() == HUDDLE_ANNOUNCED_TO_AT_MOST
    });
    assert!(
        !broadcasts
            .broadcasted::<MeetingCreated>()
            .iter()
            .any(|event| event.payload["meeting"]["id"] == quiet.get())
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_doesnt_take_part_in_a_call_can_neither_write_in_it_nor_open_its_chat(
    _app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let mallory = User::using("Mallory").await?;
    let placed = call(ada.member(), grace.member()).await?;

    let refused = send_message(placed.id, mallory.member(), Body::parse("Hi!")?)
        .await
        .unwrap_err();

    assert_eq!(refused.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("chat_conversations").await?, 0);
    broadcasts.assert_not_broadcasted::<ChatOpened>();
    Ok(())
}
