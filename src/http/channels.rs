//! Who may listen to the meetings' channels.

use laravel::prelude::*;

use crate::{MeetingAbility, MeetingUser};

/// A person's own channel, named by their key as the package writes it (`12`, not `012`): for them alone, while they
/// may use meetings.
pub(crate) async fn person<U: MeetingUser>(
    Params(person): Params<String>,
    user: Authenticated<U>,
) -> laravel::Result<bool> {
    Ok(person == user.auth_id().to_string() && user.may(MeetingAbility::Use).await?)
}
