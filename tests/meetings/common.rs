//! What the tests share: the people, the rows a meeting leaves, and the errors a change is refused with.

use laravel::db::{self, Driver, col};
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_chat::{ConversationId, Member, NewGroup, create_group};
use laravel_rust_meetings::MeetingId;

use crate::web::User;

/// Whether a full-text search finds what the test wrote: MySQL and MariaDB index a line only once it is committed, and
/// a test never commits. `concurrency.rs` searches them on a database of its own.
pub fn searches_what_the_test_wrote() -> bool {
    !matches!(
        db::default_connection().map(|connection| connection.driver()),
        Ok(Driver::MySql | Driver::MariaDb)
    )
}

/// A group conversation of `owner` with `members`, where huddles run.
pub async fn group_of(owner: &User, members: &[&User]) -> laravel::Result<ConversationId> {
    use laravel_rust_meetings::MeetingAccount;
    let group = create_group(
        owner.member(),
        NewGroup::new().with_members(members.iter().map(laravel_rust_meetings::MeetingAccount::member)),
    )
    .await?;
    Ok(group.id)
}

/// The room of the meeting `id`, as the media server knows it.
pub async fn room_of(id: MeetingId) -> laravel::Result<String> {
    Ok(db::table("meetings")
        .filter(col("id").eq(id))
        .value::<String>("room_name")
        .await?
        .unwrap())
}

/// A column of the meeting `id`.
pub async fn meeting_column<T: db::Decode + Send + 'static>(id: MeetingId, column: &str) -> laravel::Result<Option<T>> {
    db::table("meetings").filter(col("id").eq(id)).value::<T>(column).await
}

/// A column of `member`'s place in the meeting `id`.
pub async fn participant_column<T: db::Decode + Send + 'static>(
    id: MeetingId,
    member: Member,
    column: &str,
) -> laravel::Result<Option<T>> {
    let (kind, key) = match member {
        Member::Person(key) => ("person", key),
        Member::Agent(key) => ("agent", key),
        _ => unreachable!(),
    };
    db::table("meeting_participants")
        .filter(col("meeting_id").eq(id))
        .filter(col("member_kind").eq(kind))
        .filter(col("member_id").eq(key))
        .value::<T>(column)
        .await
}

/// How many rows the table has.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// The validation error under `field` with `message`, alone.
pub fn assert_invalid(error: &laravel::Error, field: &str, message: &str) {
    let Some(invalid) = error.downcast_ref::<InvalidInput>() else {
        panic!("not a validation error: {error:?}");
    };
    assert_eq!(error.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let errors: Vec<(String, Vec<String>)> = invalid
        .errors()
        .iter()
        .map(|(field, messages)| (field.clone(), messages.clone()))
        .collect();
    assert_eq!(errors, [(field.to_owned(), vec![message.to_owned()])]);
}
