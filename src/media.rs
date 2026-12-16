//! The media server that carries a meeting's sound and pictures, behind the few things the package asks of it.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::errors::Status;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Attendee, Role};

/// The media server meetings run on, such as [`LiveKit`](crate::LiveKit).
///
/// The package asks it for no more than this: a token for one attendee of one room, to open, close and leave a room,
/// and to read what it reports. A browser or a native client then connects to the media server itself, and the
/// application is out of the path of sound and pictures. Another media server, or a fake one in tests, implements the
/// same five methods.
pub trait MediaServer: Send + Sync + 'static {
    /// A token that lets `attendee`, shown as `name`, into `room` with `grants`, for as long as
    /// [`JOIN_TOKEN_SECONDS`](crate::JOIN_TOKEN_SECONDS) says.
    ///
    /// # Errors
    ///
    /// When the token can't be made.
    fn join_token(
        &self,
        room: &RoomName,
        attendee: Attendee,
        name: &str,
        grants: &Grants,
    ) -> impl Future<Output = laravel::Result<JoinToken>> + Send;

    /// Opens `room` before an attendee joins; a room that is open already stays as it is.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn open_room(&self, room: &RoomName, options: &RoomOptions) -> impl Future<Output = laravel::Result<()>> + Send;

    /// Closes `room` for everyone in it; a room that isn't open is fine.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn close_room(&self, room: &RoomName) -> impl Future<Output = laravel::Result<()>> + Send;

    /// Takes `attendee` out of `room`; someone who isn't in it is fine.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn remove(&self, room: &RoomName, attendee: Attendee) -> impl Future<Output = laravel::Result<()>> + Send;

    /// What the media server reports in a webhook with the `Authorization` header `authorization` and the body
    /// `body`, once its signature holds.
    ///
    /// # Errors
    ///
    /// [`WebhookRejected`] for a webhook whose signature doesn't hold, or whose body isn't what it signed.
    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected>;
}

/// The name of a meeting's room on the media server: random, so that knowing one room tells nothing of another.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RoomName(String);

impl RoomName {
    /// A new random name of 22 letters and digits, about 131 bits.
    pub(crate) fn random() -> laravel::Result<Self> {
        laravel_rust_support::random_token(22)
            .map(Self)
            .map_err(|error| laravel::Error::msg(error.to_string()))
    }

    /// The room called `name`, as the media server reports it.
    pub fn named(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RoomName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What an attendee may send in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Source {
    /// Their camera.
    Camera,
    /// Their microphone.
    Microphone,
    /// Their screen.
    ScreenShare,
    /// The sound of their screen.
    ScreenShareAudio,
}

/// What an attendee may do in a room, as the package derives it from their place in the meeting.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Grants {
    /// What they may send.
    pub publish: Vec<Source>,
    /// Whether they hear and see the others.
    pub subscribe: bool,
    /// Whether they may send data, such as a raised hand or a reaction.
    pub publish_data: bool,
    /// Whether they may moderate the room: mute and take out others.
    pub moderate: bool,
}

impl Grants {
    /// What a participant with `role` may do: everyone sends camera, microphone and screen and hears everyone, a
    /// host moderates as well.
    #[must_use]
    pub fn for_role(role: Role) -> Self {
        Self {
            publish: vec![
                Source::Camera,
                Source::Microphone,
                Source::ScreenShare,
                Source::ScreenShareAudio,
            ],
            subscribe: true,
            publish_data: true,
            moderate: role == Role::Host,
        }
    }

    /// What a guest a host let in may do: camera and microphone, without sharing their screen.
    #[must_use]
    pub fn for_guest() -> Self {
        Self {
            publish: vec![Source::Camera, Source::Microphone],
            subscribe: true,
            publish_data: true,
            moderate: false,
        }
    }
}

/// How the media server keeps a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RoomOptions {
    /// How long a room stays open without anyone in it, before and after the meeting, in seconds.
    pub empty_timeout_seconds: u32,
    /// How many attendees it takes at most.
    pub max_participants: u32,
}

impl Default for RoomOptions {
    fn default() -> Self {
        Self {
            empty_timeout_seconds: 300,
            max_participants: 100,
        }
    }
}

/// A token that lets one attendee into one room, with the address of the media server to connect to.
#[derive(Clone)]
#[non_exhaustive]
pub struct JoinToken {
    /// The media server's address for clients, such as `wss://media.example.com`.
    pub url: String,
    token: String,
    /// When the token stops letting them in.
    pub expires_at: Timestamp,
}

impl JoinToken {
    /// The token `token` for the media server at `url`, valid until `expires_at`.
    #[must_use]
    pub fn new(url: impl Into<String>, token: String, expires_at: Timestamp) -> Self {
        Self {
            url: url.into(),
            token,
            expires_at,
        }
    }

    /// The token itself, which lets whoever holds it into the room: hand it only to its attendee.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.token
    }
}

impl fmt::Debug for JoinToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinToken")
            .field("url", &self.url)
            .field("token", &"[redacted]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// What the media server reported, as far as the package cares.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaEvent {
    /// Someone joined a room, named as the token named them.
    Joined {
        /// The room.
        room: RoomName,
        /// Who, as the token named them, such as `p:12`.
        identity: String,
    },
    /// Someone left a room.
    Left {
        /// The room.
        room: RoomName,
        /// Who, as the token named them.
        identity: String,
    },
    /// A room closed: the last attendee left and its time ran out, or it was closed.
    Finished {
        /// The room.
        room: RoomName,
    },
    /// Anything else the media server reports, which the package doesn't act on.
    Other,
}

/// A webhook whose signature doesn't hold: it answers `401 Unauthorized`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Status)]
#[status(401)]
pub struct WebhookRejected;

impl fmt::Display for WebhookRejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the webhook's signature doesn't hold")
    }
}

impl std::error::Error for WebhookRejected {}

/// A future of the media server's answer, boxed so that the container can hold any implementation.
type Answer<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

trait AnyMediaServer: Send + Sync {
    fn join_token<'a>(
        &'a self,
        room: &'a RoomName,
        attendee: Attendee,
        name: &'a str,
        grants: &'a Grants,
    ) -> Answer<'a, JoinToken>;
    fn open_room<'a>(&'a self, room: &'a RoomName, options: &'a RoomOptions) -> Answer<'a, ()>;
    fn close_room<'a>(&'a self, room: &'a RoomName) -> Answer<'a, ()>;
    fn remove<'a>(&'a self, room: &'a RoomName, attendee: Attendee) -> Answer<'a, ()>;
    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected>;
}

impl<T: MediaServer> AnyMediaServer for T {
    fn join_token<'a>(
        &'a self,
        room: &'a RoomName,
        attendee: Attendee,
        name: &'a str,
        grants: &'a Grants,
    ) -> Answer<'a, JoinToken> {
        Box::pin(MediaServer::join_token(self, room, attendee, name, grants))
    }

    fn open_room<'a>(&'a self, room: &'a RoomName, options: &'a RoomOptions) -> Answer<'a, ()> {
        Box::pin(MediaServer::open_room(self, room, options))
    }

    fn close_room<'a>(&'a self, room: &'a RoomName) -> Answer<'a, ()> {
        Box::pin(MediaServer::close_room(self, room))
    }

    fn remove<'a>(&'a self, room: &'a RoomName, attendee: Attendee) -> Answer<'a, ()> {
        Box::pin(MediaServer::remove(self, room, attendee))
    }

    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        MediaServer::read_webhook(self, authorization, body)
    }
}

/// The media server the application gave the package, as the container holds it.
#[derive(Clone)]
pub(crate) struct Media {
    server: Arc<dyn AnyMediaServer>,
    options: RoomOptions,
}

impl fmt::Debug for Media {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Media")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl Media {
    pub(crate) fn new(server: impl MediaServer, options: RoomOptions) -> Self {
        Self {
            server: Arc::new(server),
            options,
        }
    }

    pub(crate) fn with_options(mut self, options: RoomOptions) -> Self {
        self.options = options;
        self
    }

    pub(crate) async fn join_token(
        &self,
        room: &RoomName,
        attendee: Attendee,
        name: &str,
        grants: &Grants,
    ) -> laravel::Result<JoinToken> {
        self.server.join_token(room, attendee, name, grants).await
    }

    pub(crate) async fn open_room(&self, room: &RoomName) -> laravel::Result<()> {
        self.server.open_room(room, &self.options).await
    }

    pub(crate) async fn close_room(&self, room: &RoomName) -> laravel::Result<()> {
        self.server.close_room(room).await
    }

    pub(crate) async fn remove(&self, room: &RoomName, attendee: Attendee) -> laravel::Result<()> {
        self.server.remove(room, attendee).await
    }

    pub(crate) fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        self.server.read_webhook(authorization, body)
    }
}
