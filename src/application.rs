//! What the application answers for meetings: who may do what, who acts, and whom someone may invite and find.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::auth::Authenticatable;
use laravel_rust_chat::Member;
use serde::Serialize;

use crate::messages::MEMBER_UNREACHABLE;
use crate::refused::invalid;

/// What someone may do with meetings; the application answers it in [`MeetingAccount::may`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingAbility"))]
pub enum MeetingAbility {
    /// Use meetings at all: join the meetings they take part in, start a huddle in their conversations, call.
    Use,
    /// Schedule meetings.
    Schedule,
    /// Hand out links that let guests ask to join, in meetings they host.
    InviteGuests,
    /// Act as a host in every meeting they take part in.
    Moderate,
    /// Schedule meetings that may be recorded, and start recording those they host; whoever hosts may stop it. In a call
    /// or a huddle that may be recorded, start it while they are in the room, and stop it, host or not. Nobody is
    /// recorded without their own consent, whoever may record.
    Record,
    /// Listen to, download and delete the recordings of every meeting, also of those they don't take part in, and
    /// withdraw a consent on an attendee's request.
    ManageRecordings,
    /// Write in the chat of the meetings they take part in, and see it beside the room: an application with a chat
    /// answers it as it answers whether someone may use that.
    Chat,
}

/// Whoever acts with meetings: a person signed in, or an AI agent through MCP, as a member of the application.
pub trait MeetingAccount: Send + Sync {
    /// Who acts.
    fn member(&self) -> Member;

    /// The name the others see in the room.
    fn display_name(&self) -> String;

    /// Whether the account may do `ability`.
    fn may(&self, ability: MeetingAbility) -> impl Future<Output = laravel::Result<bool>> + Send;
}

impl<A: MeetingAccount + ?Sized> MeetingAccount for &A {
    fn member(&self) -> Member {
        (**self).member()
    }

    fn display_name(&self) -> String {
        (**self).display_name()
    }

    fn may(&self, ability: MeetingAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        (**self).may(ability)
    }
}

/// The application's account, as the routes see it: a person who signs in.
///
/// ```ignore
/// impl MeetingAccount for User {
///     fn member(&self) -> Member {
///         Member::Person(self.id)
///     }
///
///     fn display_name(&self) -> String {
///         self.name.clone()
///     }
///
///     async fn may(&self, ability: MeetingAbility) -> laravel::Result<bool> {
///         self.has_permission(match ability { MeetingAbility::Use => "meetings.use", /* … */ }).await
///     }
/// }
///
/// impl MeetingUser for User {}
/// ```
pub trait MeetingUser: MeetingAccount + Authenticatable<Id = i64> {}

/// The people and agents of the application, as far as meetings ask.
///
/// Give it to the package with
/// [`MeetingsServiceProvider::directory`](crate::MeetingsServiceProvider::directory); without one, nobody can be
/// invited or called, only huddles in conversations of the chat start, and everyone may be in them.
pub trait MeetingDirectory: Send + Sync + 'static {
    /// Which of `members` may be in meetings at all now, all in one go: those for whom
    /// [`may`](MeetingAccount::may) would answer [`Use`](MeetingAbility::Use) with yes. An account that is switched off
    /// or deleted, or without the right, isn't, and nobody is while the application has meetings switched off.
    ///
    /// The package asks it whenever someone comes into a room, whenever a meeting needs another host, and in the job
    /// [`RecheckRooms`](crate::RecheckRooms), which the application dispatches wherever the answer turns to no.
    fn admitted(&self, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send;

    /// Which of `members` `by` may invite or call, all in one go: people who are there and not barred, and agents `by`
    /// may use. Whoever it leaves out the route refuses, before anything is written.
    fn reachable(&self, by: Member, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send;

    /// Up to `limit` people and agents whose names contain `name`, in the order to show them, whom `by` may invite or
    /// call: only those [`reachable`](Self::reachable) would keep. The search of the pages and the MCP tool
    /// `meeting_people` show what it finds, with the names the chat's directory gives them; a member it finds that the
    /// chat doesn't know is left out, and so is `by`.
    fn search(&self, by: Member, name: &str, limit: usize)
    -> impl Future<Output = laravel::Result<Vec<Member>>> + Send;
}

type Answer<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

trait AnyDirectory: Send + Sync {
    fn admitted<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<Member>>;

    fn reachable<'a>(&'a self, by: Member, members: &'a [Member]) -> Answer<'a, Vec<Member>>;

    fn search<'a>(&'a self, by: Member, name: &'a str, limit: usize) -> Answer<'a, Vec<Member>>;
}

impl<T: MeetingDirectory> AnyDirectory for T {
    fn admitted<'a>(&'a self, members: &'a [Member]) -> Answer<'a, Vec<Member>> {
        Box::pin(MeetingDirectory::admitted(self, members))
    }

    fn reachable<'a>(&'a self, by: Member, members: &'a [Member]) -> Answer<'a, Vec<Member>> {
        Box::pin(MeetingDirectory::reachable(self, by, members))
    }

    fn search<'a>(&'a self, by: Member, name: &'a str, limit: usize) -> Answer<'a, Vec<Member>> {
        Box::pin(MeetingDirectory::search(self, by, name, limit))
    }
}

/// What the application gave the package, as the container holds it.
#[derive(Clone, Default)]
pub(crate) struct Application {
    directory: Option<Arc<dyn AnyDirectory>>,
    privacy_notice: Option<Arc<str>>,
    records_calls_and_huddles: bool,
}

impl fmt::Debug for Application {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Application")
            .field("directory", &self.directory.is_some())
            .field("privacy_notice", &self.privacy_notice)
            .field("records_calls_and_huddles", &self.records_calls_and_huddles)
            .finish()
    }
}

impl Application {
    pub(crate) fn with_directory(&mut self, directory: impl MeetingDirectory) {
        self.directory = Some(Arc::new(directory));
    }

    pub(crate) fn with_privacy_notice(&mut self, url: String) {
        self.privacy_notice = Some(url.into());
    }

    pub(crate) const fn record_calls_and_huddles(&mut self) {
        self.records_calls_and_huddles = true;
    }

    /// Whether calls and huddles that start now may be recorded, as far as the media server can.
    pub(crate) const fn records_calls_and_huddles(&self) -> bool {
        self.records_calls_and_huddles
    }

    /// The address of the application's privacy notice, for the pages.
    #[cfg(feature = "ui")]
    pub(crate) fn privacy_notice(&self) -> Option<String> {
        self.privacy_notice.as_deref().map(str::to_owned)
    }

    /// Those of `members` who may be in meetings now, in their order; all of them without a directory.
    pub(crate) async fn admitted(&self, members: &[Member]) -> laravel::Result<Vec<Member>> {
        let mut admitted = members.to_vec();
        if let (Some(directory), false) = (&self.directory, members.is_empty()) {
            let answer = directory.admitted(members).await?;
            admitted.retain(|member| answer.contains(member));
        }
        Ok(admitted)
    }

    /// Up to `limit` people and agents whose names contain `name`, whom `by` may invite; none without a directory.
    pub(crate) async fn find(&self, by: Member, name: &str, limit: usize) -> laravel::Result<Vec<Member>> {
        match &self.directory {
            Some(directory) => directory.search(by, name, limit).await,
            None => Ok(Vec::new()),
        }
    }

    /// A validation error (`422`) under `field` unless `by` may invite every one of `members` but themselves.
    pub(crate) async fn check_reachable(&self, field: &str, by: Member, members: &[Member]) -> laravel::Result<()> {
        let others: Vec<Member> = members.iter().copied().filter(|member| *member != by).collect();
        if others.is_empty() {
            return Ok(());
        }
        let reachable = match &self.directory {
            Some(directory) => directory.reachable(by, &others).await?,
            None => Vec::new(),
        };
        if others.iter().all(|member| reachable.contains(member)) {
            Ok(())
        } else {
            Err(invalid(field, MEMBER_UNREACHABLE))
        }
    }
}
