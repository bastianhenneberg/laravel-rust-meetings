//! Finding whom to invite or call by name, as the application's directory finds them: only people and agents the
//! person may invite, so that the search shows nobody an invitation would refuse.

use std::fmt;

use laravel_rust_chat::Profiled;

use crate::MeetingAccount;
use crate::application::Application;
use crate::messages::NAME_SEARCH_INVALID;

/// How many people and agents a search finds at most.
pub const PEOPLE_FOUND: usize = 20;

/// The longest text a search for a name takes, in characters.
pub const MAX_NAME_SEARCH_CHARS: usize = 100;

/// Text to find people and agents by: a part of a name.
///
/// ```
/// use laravel_rust_meetings::NameSearch;
///
/// assert_eq!(NameSearch::parse("  Ada ")?.as_str(), "Ada");
/// assert!(NameSearch::parse(" ").is_err());
/// # Ok::<(), laravel_rust_meetings::NameSearchInvalid>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameSearch(String);

impl NameSearch {
    /// The search for `text`, without the whitespace around it.
    ///
    /// # Errors
    ///
    /// [`NameSearchInvalid`] for text that shows nothing, is longer than [`MAX_NAME_SEARCH_CHARS`], or has a control
    /// character or a bidi embedding, override or isolate.
    pub fn parse(text: &str) -> Result<Self, NameSearchInvalid> {
        let text = text.trim();
        let turns_around = |c: char| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if text.is_empty()
            || text.chars().count() > MAX_NAME_SEARCH_CHARS
            || text.chars().any(|c| c.is_control() || turns_around(c))
        {
            return Err(NameSearchInvalid);
        }
        Ok(Self(text.to_owned()))
    }

    /// The text searched for.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Text that is no [`NameSearch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NameSearchInvalid;

impl fmt::Display for NameSearchInvalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(NAME_SEARCH_INVALID)
    }
}

impl std::error::Error for NameSearchInvalid {}

/// Up to [`PEOPLE_FOUND`] people and agents whose names match `name`, whom `by` may invite or call, with how the
/// application shows them; `by` themselves never. Without a directory, nobody is found.
///
/// # Errors
///
/// The application's error.
pub async fn find_people(by: &impl MeetingAccount, name: &NameSearch) -> laravel::Result<Vec<Profiled>> {
    let me = by.member();
    let mut found = laravel::resolve::<Application>()
        .await?
        .find(me, name.as_str(), PEOPLE_FOUND)
        .await?;
    found.retain(|member| *member != me);
    found.truncate(PEOPLE_FOUND);
    laravel_rust_chat::profiled(&found).await
}
