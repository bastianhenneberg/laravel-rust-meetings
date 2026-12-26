//! What a member set for themselves in meetings.

use laravel::db::{self, values};
use laravel_rust_chat::Member;
use serde::Serialize;

use crate::rows::{columns_of, is_member};

/// What a member set for themselves; until they do, what [`Default`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "MeetingSettings"))]
pub struct MeetingSettings {
    /// Whether a call that rings for them plays a sound.
    pub ring_sound: bool,
}

impl Default for MeetingSettings {
    fn default() -> Self {
        Self { ring_sound: true }
    }
}

impl MeetingSettings {
    /// The settings with the ringtone on or off.
    #[must_use]
    pub const fn with_ring_sound(mut self, ring_sound: bool) -> Self {
        self.ring_sound = ring_sound;
        self
    }
}

/// What `member` set for themselves: one query.
///
/// # Errors
///
/// The database's error.
pub async fn settings_of(member: Member) -> laravel::Result<MeetingSettings> {
    let ring_sound: Option<bool> = db::table("meeting_member_settings")
        .filter(is_member(member, "member")?)
        .value("ring_sound")
        .await?;
    Ok(ring_sound.map_or_else(MeetingSettings::default, |ring_sound| MeetingSettings { ring_sound }))
}

/// Sets `settings` for `member`.
///
/// # Errors
///
/// The database's error.
pub async fn change_settings(member: Member, settings: MeetingSettings) -> laravel::Result<()> {
    let (kind, id) = columns_of(member)?;
    db::table("meeting_member_settings")
        .upsert(
            [values! { member_kind: kind, member_id: id, ring_sound: settings.ring_sound }],
            ["member_kind", "member_id"],
            ["ring_sound"],
        )
        .await
        .map(drop)
}

/// Deletes what `member` set.
pub(crate) async fn forget(member: Member) -> laravel::Result<()> {
    db::table("meeting_member_settings")
        .filter(is_member(member, "member")?)
        .delete()
        .await
        .map(drop)
}
