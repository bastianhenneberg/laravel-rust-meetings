//! The media server that carries a meeting's sound and pictures, behind the few things the package asks of it.

use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use laravel::errors::Status;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::storing::RecordingStore;
use crate::{Attendee, Consented};

/// The media server meetings run on, such as [`LiveKit`](crate::LiveKit).
///
/// The package asks it for no more than this: a token for one attendee of one room, to open, close and leave a room,
/// and to read what it reports. A browser or a native client then connects to the media server itself, and the
/// application is out of the path of sound and pictures. Another media server, or a fake one in tests, implements the
/// same methods; the ones for recording only when it records, or did, as [`can_record`](Self::can_record) says.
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

    /// Which of `rooms` are open now. A room that closed without the package hearing it, as when a webhook got lost,
    /// is not among them, and its meeting ends ([`SweepMeetings`](crate::SweepMeetings)).
    ///
    /// # Errors
    ///
    /// When the media server can't be reached, refuses, or answers what can't be read: no room is then taken for
    /// closed.
    fn open_rooms(&self, rooms: &[RoomName]) -> impl Future<Output = laravel::Result<Vec<RoomName>>> + Send;

    /// What the media server reports in a webhook with the `Authorization` header `authorization` and the body
    /// `body`, once its signature holds.
    ///
    /// # Errors
    ///
    /// [`WebhookRejected`] for a webhook whose signature doesn't hold, or whose body isn't what it signed.
    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected>;

    /// Whether it can record, as it is set up: without, no track is started and no page offers it. What it records
    /// already, such as when it was set up otherwise before, is still stopped with the methods below.
    fn can_record(&self) -> bool {
        false
    }

    /// Shows `notice` to everyone in `room`, guests and who joins later included, until the next one; a room that
    /// isn't open is fine. Nobody is recorded before it is shown.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn announce(&self, _room: &RoomName, _notice: &RoomNotice) -> impl Future<Output = laravel::Result<()>> + Send {
        records_nothing()
    }

    /// The microphones that are on or muted in `room` now; none in a room that isn't open.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn microphones(&self, _room: &RoomName) -> impl Future<Output = laravel::Result<Vec<Microphone>>> + Send {
        records_nothing()
    }

    /// Starts recording the sound of `track` in `room`, whose attendee `consent` proves to have agreed, into the file
    /// `file` of the folder for recordings.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses, such as when it has no room for another recording.
    fn start_recording(
        &self,
        _room: &RoomName,
        _track: &TrackId,
        _file: &str,
        _consent: &Consented,
    ) -> impl Future<Output = laravel::Result<CaptureId>> + Send {
        records_nothing()
    }

    /// What it records in `room` now.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn captures(&self, _room: &RoomName) -> impl Future<Output = laravel::Result<Vec<Capture>>> + Send {
        records_nothing()
    }

    /// Stops the recording `capture`; one that is over is fine.
    ///
    /// # Errors
    ///
    /// When the media server can't be reached or refuses.
    fn stop_recording(&self, _capture: &CaptureId) -> impl Future<Output = laravel::Result<()>> + Send {
        records_nothing()
    }
}

fn records_nothing<T: Send>() -> impl Future<Output = laravel::Result<T>> + Send {
    std::future::ready(Err(laravel::Error::msg("this media server records nothing")))
}

/// The media server's key of a track someone sends in a room, a new one each time they turn it on anew.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackId(String);

impl TrackId {
    /// The track called `id`, as the media server reports it.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The media server's key of a recording of one track.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CaptureId(String);

impl CaptureId {
    /// The recording called `id`, as the media server reports it.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Someone's microphone in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    /// Whose.
    pub attendee: Attendee,
    /// The track it sends.
    pub track: TrackId,
}

/// A track the media server records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    /// The recording.
    pub id: CaptureId,
    /// What it records.
    pub track: TrackId,
}

/// Where a recording of a track stands, as the media server reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CaptureState {
    /// It records, since then when the media server says.
    Active {
        /// Since when.
        since: Option<Timestamp>,
    },
    /// It is over, and its file is complete.
    Ended,
    /// It broke off or never started.
    Failed,
}

/// What everyone in a room is shown, by the media server itself: a guest has no other channel to hear of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RoomNotice {
    /// Who is recorded while the meeting is; nothing while it isn't.
    pub recording: Option<Recorded>,
}

/// Who is recorded in a meeting that is recorded: maybe nobody yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Recorded {
    /// What the host asked everyone for: their sound, a transcript, or both.
    pub records: crate::Records,
    /// The attendees whose sound is recorded now to be kept, or is about to be.
    pub attendees: Vec<Attendee>,
    /// The attendees whose words are written down from what is recorded now, or is about to be.
    pub transcribed: Vec<Attendee>,
    /// Whether the media server can't record them now, such as while it is down: nobody is recorded until it is back.
    pub interrupted: bool,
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
///
/// Moderating isn't among it, for a host neither: the package checks who takes someone out or ends the meeting and
/// tells the media server itself. A browser that may administer its room could take the notice of a recording away.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Grants {
    /// What they may send.
    pub publish: Vec<Source>,
    /// Whether they hear and see the others.
    pub subscribe: bool,
    /// Whether they may send data, such as a raised hand or a reaction.
    pub publish_data: bool,
}

impl Grants {
    /// What a participant may do, a host or not: send camera, microphone and screen, and hear and see everyone.
    #[must_use]
    pub fn for_participant() -> Self {
        Self {
            publish: vec![
                Source::Camera,
                Source::Microphone,
                Source::ScreenShare,
                Source::ScreenShareAudio,
            ],
            subscribe: true,
            publish_data: true,
        }
    }

    /// What a guest a host let in may do: camera and microphone, without sharing their screen.
    #[must_use]
    pub fn for_guest() -> Self {
        Self {
            publish: vec![Source::Camera, Source::Microphone],
            subscribe: true,
            publish_data: true,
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
    /// Someone turned their microphone on for the first time since they joined.
    MicrophoneOn {
        /// The room.
        room: RoomName,
    },
    /// A recording of a track started, ended or failed.
    Captured {
        /// The room.
        room: RoomName,
        /// The recording, and what it records.
        capture: Capture,
        /// Where it stands.
        state: CaptureState,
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
    fn open_rooms<'a>(&'a self, rooms: &'a [RoomName]) -> Answer<'a, Vec<RoomName>>;
    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected>;
    fn can_record(&self) -> bool;
    fn announce<'a>(&'a self, room: &'a RoomName, notice: &'a RoomNotice) -> Answer<'a, ()>;
    fn microphones<'a>(&'a self, room: &'a RoomName) -> Answer<'a, Vec<Microphone>>;
    fn start_recording<'a>(
        &'a self,
        room: &'a RoomName,
        track: &'a TrackId,
        file: &'a str,
        consent: &'a Consented,
    ) -> Answer<'a, CaptureId>;
    fn captures<'a>(&'a self, room: &'a RoomName) -> Answer<'a, Vec<Capture>>;
    fn stop_recording<'a>(&'a self, capture: &'a CaptureId) -> Answer<'a, ()>;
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

    fn open_rooms<'a>(&'a self, rooms: &'a [RoomName]) -> Answer<'a, Vec<RoomName>> {
        Box::pin(MediaServer::open_rooms(self, rooms))
    }

    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        MediaServer::read_webhook(self, authorization, body)
    }

    fn can_record(&self) -> bool {
        MediaServer::can_record(self)
    }

    fn announce<'a>(&'a self, room: &'a RoomName, notice: &'a RoomNotice) -> Answer<'a, ()> {
        Box::pin(MediaServer::announce(self, room, notice))
    }

    fn microphones<'a>(&'a self, room: &'a RoomName) -> Answer<'a, Vec<Microphone>> {
        Box::pin(MediaServer::microphones(self, room))
    }

    fn start_recording<'a>(
        &'a self,
        room: &'a RoomName,
        track: &'a TrackId,
        file: &'a str,
        consent: &'a Consented,
    ) -> Answer<'a, CaptureId> {
        Box::pin(MediaServer::start_recording(self, room, track, file, consent))
    }

    fn captures<'a>(&'a self, room: &'a RoomName) -> Answer<'a, Vec<Capture>> {
        Box::pin(MediaServer::captures(self, room))
    }

    fn stop_recording<'a>(&'a self, capture: &'a CaptureId) -> Answer<'a, ()> {
        Box::pin(MediaServer::stop_recording(self, capture))
    }
}

/// The media server the application gave the package, as the container holds it.
#[derive(Clone)]
pub(crate) struct Media {
    server: Arc<dyn AnyMediaServer>,
    options: RoomOptions,
    store: Option<RecordingStore>,
}

impl fmt::Debug for Media {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Media")
            .field("options", &self.options)
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

impl Media {
    pub(crate) fn new(server: impl MediaServer, options: RoomOptions) -> Self {
        Self {
            server: Arc::new(server),
            options,
            store: None,
        }
    }

    pub(crate) fn with_options(mut self, options: RoomOptions) -> Self {
        self.options = options;
        self
    }

    pub(crate) fn keeping_recordings(mut self, store: RecordingStore) -> Self {
        self.store = Some(store);
        self
    }

    /// Where recordings are kept; nothing when the application keeps none.
    pub(crate) const fn store(&self) -> Option<&RecordingStore> {
        self.store.as_ref()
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

    pub(crate) async fn open_rooms(&self, rooms: &[RoomName]) -> laravel::Result<Vec<RoomName>> {
        self.server.open_rooms(rooms).await
    }

    pub(crate) fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        self.server.read_webhook(authorization, body)
    }

    /// Whether a meeting can be recorded: the media server records, and the application keeps what it records.
    pub(crate) fn can_record(&self) -> bool {
        self.server.can_record() && self.store.is_some()
    }

    pub(crate) async fn announce(&self, room: &RoomName, notice: &RoomNotice) -> laravel::Result<()> {
        self.server.announce(room, notice).await
    }

    pub(crate) async fn microphones(&self, room: &RoomName) -> laravel::Result<Vec<Microphone>> {
        self.server.microphones(room).await
    }

    pub(crate) async fn start_recording(
        &self,
        room: &RoomName,
        track: &TrackId,
        file: &str,
        consent: &Consented,
    ) -> laravel::Result<CaptureId> {
        self.server.start_recording(room, track, file, consent).await
    }

    pub(crate) async fn captures(&self, room: &RoomName) -> laravel::Result<Vec<Capture>> {
        self.server.captures(room).await
    }

    pub(crate) async fn stop_recording(&self, capture: &CaptureId) -> laravel::Result<()> {
        self.server.stop_recording(capture).await
    }
}
