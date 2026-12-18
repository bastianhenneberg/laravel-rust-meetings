//! A meeting that may be recorded, with people whose microphones are on, as the tests of recording share it.

use laravel::db::{self, col};
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, ConsentKind, MeetingAccount, MeetingId, Microphone, NewMeeting, Records, SyncRecording, TrackId,
    give_consent, join, schedule, start_recording, withdraw_consent,
};

use crate::common::room_of;
use crate::web::{User, asked_about, in_room};

/// A meeting Ada hosts with Grace and Alan, which allows recording and runs.
pub struct Scene {
    pub ada: User,
    pub grace: User,
    pub alan: User,
    pub id: MeetingId,
    pub room: String,
}

impl Scene {
    pub async fn new() -> laravel::Result<Self> {
        let ada = User::recorder("Ada").await?;
        let grace = User::using("Grace").await?;
        let alan = User::using("Alan").await?;
        let review = NewMeeting::titled(Title::parse("Review")?)
            .with_members([grace.member(), alan.member()])
            .letting_guests_in()
            .allowing_recording();
        let id = schedule(ada.member(), review).await?.id;
        join(id, &ada).await?;
        Ok(Self {
            ada,
            grace,
            alan,
            id,
            room: room_of(id).await?,
        })
    }

    /// `attendee`'s microphone is on, as the track `track`.
    pub fn microphone(&self, attendee: Attendee, track: &str) {
        let track = TrackId::new(format!("{track}-{}", self.room));
        in_room(&self.room, |room| room.microphones.push(Microphone { attendee, track }));
    }

    pub async fn consents(&self, attendee: Attendee) -> laravel::Result<()> {
        give_consent(self.id, attendee, ConsentKind::Recording).await
    }

    /// Ada starts recording, and the media server follows.
    pub async fn starts(&self, app: &Application) -> laravel::Result<()> {
        start_recording(self.id, &self.ada, Records::Sound).await?;
        self.sync(app).await;
        Ok(())
    }

    pub async fn withdraws(&self, attendee: Attendee) -> laravel::Result<()> {
        withdraw_consent(self.id, attendee, ConsentKind::Recording).await
    }

    pub async fn sync(&self, app: &Application) {
        app.job(SyncRecording::of(self.id)).await.assert_succeeded();
    }

    /// The tracks the media server records, without the room in their names.
    pub fn recorded(&self) -> Vec<String> {
        let suffix = format!("-{}", self.room);
        in_room(&self.room, |room| {
            room.captures
                .iter()
                .map(|capture| capture.track.as_str().trim_end_matches(&suffix).to_owned())
                .collect()
        })
    }

    /// Who the room shows as recorded; nothing while it shows no recording.
    pub fn shown(&self) -> Option<Vec<Attendee>> {
        in_room(&self.room, |room| {
            room.notice
                .recording
                .as_ref()
                .map(|recorded| recorded.attendees.clone())
        })
    }

    /// Whether the room shows that its recording is interrupted.
    pub fn interrupted(&self) -> bool {
        in_room(&self.room, |room| {
            room.notice
                .recording
                .as_ref()
                .is_some_and(|recorded| recorded.interrupted)
        })
    }

    /// What the media server was asked besides rooms and tokens, the verbs alone.
    pub fn steps(&self) -> Vec<String> {
        asked_about(&self.room)
            .iter()
            .filter_map(|line| line.split(' ').next())
            .filter(|verb| ["announce", "record", "stop"].contains(verb))
            .map(str::to_owned)
            .collect()
    }
}

pub fn attending(user: &User) -> Attendee {
    Attendee::Member(user.member())
}

/// The states of the tracks, oldest first.
pub async fn states() -> laravel::Result<Vec<String>> {
    db::table("meeting_recording_tracks")
        .order_by("id")
        .pluck("state")
        .await
}

pub async fn withdrawn_tracks() -> laravel::Result<u64> {
    db::table("meeting_recording_tracks")
        .filter(col("withdrawn_at").is_not_null())
        .count()
        .await
}
