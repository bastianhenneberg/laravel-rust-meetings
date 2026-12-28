//! Adding meetings to an application.

use laravel::config::app::App;
use laravel::config::filesystems::Filesystems;
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::MeetingDirectory;
use crate::application::Application;
use crate::expiring::{MeetingRetention, PruneMeetings};
use crate::jobs::SweepMeetings;
use crate::media::{Media, MediaServer, RoomOptions};
use crate::recordings::SweepRecordings;
use crate::storing::{PruneRecordings, RecordingStore, RetentionDays};
use crate::transcribing::{Transcriber, Transcription};
use crate::transcripts::{PruneTranscripts, TranscriptRetention};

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
    transcription: Transcription,
    transcript_retention: TranscriptRetention,
    meeting_retention: MeetingRetention,
}

impl MeetingsServiceProvider {
    /// Meetings on `media`, such as [`LiveKit`](crate::LiveKit), with the default [`RoomOptions`].
    pub fn on(media: impl MediaServer) -> Self {
        Self {
            media: Media::new(media, RoomOptions::default()),
            application: Application::default(),
            transcription: Transcription::default(),
            transcript_retention: TranscriptRetention::default(),
            meeting_retention: MeetingRetention::default(),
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

    /// Lets calls and huddles be recorded, by whoever takes part, is in the room and may
    /// [`Record`](crate::MeetingAbility::Record); each attendee is recorded only with their own consent, as in a
    /// scheduled meeting. Without, only meetings scheduled with a recording are: check first that the application's
    /// privacy notice says so.
    ///
    /// It holds for the calls and huddles that start from then on, and only where recordings are
    /// [kept](Self::keeping_recordings).
    pub const fn recording_calls_and_huddles(mut self) -> Self {
        self.application.record_calls_and_huddles();
        self
    }

    /// Writes down what attendees say who consent to a transcript, with `transcriber`, such as a Whisper server of the
    /// application's own: without one, no recording asks for a transcript.
    ///
    /// It runs in the job [`TranscribeTrack`](crate::TranscribeTrack), one for each track, on the queue
    /// `transcripts`: without a worker for that queue, no transcript is written.
    pub fn transcribe_with(mut self, transcriber: impl Transcriber) -> Self {
        self.transcription = Transcription::by(transcriber);
        self
    }

    /// Keeps transcripts for `days` after their recording stopped, rather than [`RetentionDays::YEAR`].
    pub const fn keeping_transcripts_for(mut self, days: RetentionDays) -> Self {
        self.transcript_retention = TranscriptRetention(days);
        self
    }

    /// Keeps a meeting's guests, when anyone came and left, and the meeting itself with its consents for `days` after
    /// it ended, rather than [`RetentionDays::YEAR`]; its consents stay longer while a recording or a transcript of it
    /// is kept ([`PruneMeetings`]).
    pub const fn keeping_meetings_for(mut self, days: RetentionDays) -> Self {
        self.meeting_retention = MeetingRetention(days);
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
        app.instance(self.transcription.clone());
        app.instance(self.transcript_retention);
        app.instance(self.meeting_retention);
        app.migrations().add(migrations());
        app.translations(laravel::embed!("lang"));
        app.discover(env!("CARGO_CRATE_NAME"));
        app.schedule().job(SweepMeetings::default()).every_minute();
        app.schedule().job(SweepRecordings::default()).every_five_minutes();
        app.schedule().job(PruneRecordings::default()).daily();
        app.schedule().job(PruneTranscripts::default()).daily();
        app.schedule().job(PruneMeetings::default()).daily();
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
