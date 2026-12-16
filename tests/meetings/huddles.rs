//! Huddles: one running meeting per conversation of the chat, which its members join as they come.

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_meetings::{MeetingAccount, MeetingCreated, MeetingEnded, MeetingKind, end, join, start_huddle};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::web::{self, User, asked_about};

#[laravel::test(app = web::create_app)]
async fn a_huddle_starts_with_its_starter_as_host_and_tells_the_others(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;

    let started = start_huddle(conversation, ada.member()).await?;

    assert!(started.is_new);
    assert_eq!(started.meeting.kind, MeetingKind::Instant);
    assert_eq!(started.meeting.conversation_id, Some(conversation));
    assert_eq!(count("meeting_participants").await?, 1);
    assert_eq!(
        participant_column::<String>(started.meeting.id, ada.member(), "role").await?,
        Some("host".to_owned())
    );
    assert_eq!(
        meeting_column::<i64>(started.meeting.id, "running_key").await?,
        Some(conversation.get())
    );
    broadcasts.assert_broadcasted_times::<MeetingCreated>(1);
    broadcasts.assert_broadcasted_where::<MeetingCreated>(|event| {
        event.channels == [format!("private-meetings.members.person.{}", grace.id)]
            && event.payload["meeting"]["id"] == started.meeting.id.get()
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_starts_a_running_huddle_takes_part_in_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;
    let first = start_huddle(conversation, ada.member()).await?;

    let second = start_huddle(conversation, grace.member()).await?;

    assert!(!second.is_new);
    assert_eq!(second.meeting.id, first.meeting.id);
    assert_eq!(count("meetings").await?, 1);
    assert_eq!(
        participant_column::<String>(first.meeting.id, grace.member(), "role").await?,
        Some("member".to_owned())
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_member_of_the_conversation_joins_and_each_join_opens_the_room(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting;
    let room = room_of(huddle.id).await?;

    let joined = join(huddle.id, &grace).await?;
    join(huddle.id, &ada).await?;

    assert_eq!(joined.attendee.to_string(), format!("p:{}", grace.id));
    assert_eq!(joined.token.url, "wss://media.test");
    assert!(meeting_column::<Timestamp>(huddle.id, "started_at").await?.is_some());
    assert_eq!(
        asked_about(&room),
        [
            format!("open {room} 100"),
            format!("token {room} p:{} publish=4", grace.id),
            format!("open {room} 100"),
            format!("token {room} p:{} publish=4 moderate", ada.id),
        ]
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_isnt_in_the_conversation_finds_no_huddle(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let outsider = User::using("Outsider").await?;
    let conversation = group_of(&ada, &[]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting;

    let joining = join(huddle.id, &outsider).await.unwrap_err();
    let starting = start_huddle(conversation, outsider.member()).await.unwrap_err();

    assert_eq!(joining.status(), StatusCode::NOT_FOUND);
    assert_eq!(starting.status(), StatusCode::NOT_FOUND);
    assert_eq!(count("meeting_participants").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_ended_huddle_frees_its_conversation_for_the_next(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;
    let first = start_huddle(conversation, ada.member()).await?.meeting;

    end(first.id, &ada).await?;
    let late = join(first.id, &ada).await.unwrap_err();
    let next = start_huddle(conversation, grace.member()).await?;

    assert_eq!(late.status(), StatusCode::CONFLICT);
    assert!(next.is_new);
    assert_ne!(next.meeting.id, first.id);
    assert_eq!(meeting_column::<i64>(first.id, "running_key").await?, None);
    assert!(meeting_column::<Timestamp>(first.id, "ended_at").await?.is_some());
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.payload["meeting_id"] == first.id.get());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_a_host_ends_a_meeting_unless_they_moderate(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let moderator = User::may_do(
        "Moderator",
        &[
            laravel_rust_meetings::MeetingAbility::Use,
            laravel_rust_meetings::MeetingAbility::Moderate,
        ],
    )
    .await?;
    let conversation = group_of(&ada, &[&grace, &moderator]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting;
    join(huddle.id, &grace).await?;
    join(huddle.id, &moderator).await?;

    let refused = end(huddle.id, &grace).await.unwrap_err();
    end(huddle.id, &moderator).await?;

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        participant_column::<String>(huddle.id, moderator.member(), "role").await?,
        Some("member".to_owned())
    );
    assert!(meeting_column::<Timestamp>(huddle.id, "ended_at").await?.is_some());
    Ok(())
}
