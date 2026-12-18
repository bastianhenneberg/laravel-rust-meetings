//! Adding meetings to an application.

use laravel::config::app::App;
use laravel::config::filesystems::Filesystems;
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::MeetingDirectory;
use crate::application::Application;
use crate::media::{Media, MediaServer, RoomOptions};
use crate::recordings::SweepRecordings;
use crate::storing::{PruneRecordings, RecordingStore};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Adds meetings to an application: their tables, their jobs, the media server they run on, and what the application
/// chose. The chat's provider comes first, whose conversations a huddle runs in.
///
/// ```no_run
/// use laravel::Application;
/// use laravel_rust_chat::ChatServiceProvider;
/// use laravel_rust_meetings::{ApiSecret, LiveKit, MeetingsServiceProvider};
///
/// # fn example() -> laravel::Result<()> {
/// let secret = ApiSecret::new(std::env::var("LIVEKIT_API_SECRET")?);
/// let livekit = LiveKit::new("wss://media.example.com", "meetings", secret)?;
/// let app = Application::configure().with_providers(|providers| {
///     providers.add(ChatServiceProvider::new());
///     providers.add(MeetingsServiceProvider::on(livekit));
/// });
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use]
pub struct MeetingsServiceProvider {
    media: Media,
    application: Application,
}

impl MeetingsServiceProvider {
    /// Meetings on `media`, such as [`LiveKit`](crate::LiveKit), with the default [`RoomOptions`].
    pub fn on(media: impl MediaServer) -> Self {
        Self {
            media: Media::new(media, RoomOptions::default()),
            application: Application::default(),
        }
    }

    /// The same with the rooms kept as `options` say.
    pub fn with_room_options(mut self, options: RoomOptions) -> Self {
        self.media = self.media.with_options(options);
        self
    }

    /// Keeps what meetings record as `store` says: without, no meeting can be recorded, whatever the media server can.
    pub fn keeping_recordings(mut self, store: RecordingStore) -> Self {
        self.media = self.media.keeping_recordings(store);
        self
    }

    /// The address of the application's privacy notice, which a guest reads before they ask to join and everyone before
    /// they consent to be recorded; without one, no page links to one.
    pub fn privacy_notice(mut self, url: impl Into<String>) -> Self {
        self.application.with_privacy_notice(url.into());
        self
    }

    /// Lets people and agents be invited and called as `directory` says; without one, only huddles start.
    pub fn directory(mut self, directory: impl MeetingDirectory) -> Self {
        self.application.with_directory(directory);
        self
    }
}

impl ServiceProvider for MeetingsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.instance(self.media.clone());
        app.instance(self.application.clone());
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        app.schedule().job(SweepRecordings::default()).every_five_minutes();
        app.schedule().job(PruneRecordings::default()).daily();
    }

    /// Refuses to start while recordings are to be kept on a disk that isn't there or isn't local, or on two disks that
    /// share a folder.
    fn boot(&self, app: &Container) -> impl Future<Output = laravel::Result<()>> + Send {
        let checked = match self.media.store() {
            Some(store) => store.check(
                app.config().section::<Filesystems>(),
                &app.config().section::<App>().base_path,
            ),
            None => Ok(()),
        };
        std::future::ready(checked)
    }
}
