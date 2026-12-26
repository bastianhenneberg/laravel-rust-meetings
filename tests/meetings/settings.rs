//! What a member set for themselves: whether a call plays a sound.

use laravel::testing::prelude::*;
use laravel_rust_meetings::{ForgetMember, MeetingAccount, MeetingSettings, change_settings, settings_of};
use serde_json::json;

use crate::common::count;
use crate::web::{self, ASSISTANT, User, send};

#[laravel::test(app = web::create_app)]
async fn the_ringtone_is_on_until_the_member_turns_it_off_for_themselves(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let settings = async |user: &User| send(&app, "GET", "/meetings/settings", Some(user), None).await;

    settings(&ada)
        .await
        .assert_ok()
        .assert_json(json!({ "ring_sound": true }));
    assert_eq!(count("meeting_member_settings").await?, 0);

    for ring_sound in [false, true, false] {
        send(
            &app,
            "PUT",
            "/meetings/settings",
            Some(&ada),
            Some(json!({ "ring_sound": ring_sound })),
        )
        .await
        .assert_no_content();
        settings(&ada)
            .await
            .assert_ok()
            .assert_json(json!({ "ring_sound": ring_sound }));
    }

    assert_eq!(count("meeting_member_settings").await?, 1);
    settings(&grace).await.assert_json(json!({ "ring_sound": true }));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_change_without_a_readable_value_changes_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;

    for input in [json!({}), json!({ "ring_sound": "loud" })] {
        send(&app, "PUT", "/meetings/settings", Some(&ada), Some(input))
            .await
            .assert_unprocessable();
    }

    assert_eq!(count("meeting_member_settings").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_is_forgotten_leaves_no_settings_behind(app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let silent = MeetingSettings::default().with_ring_sound(false);
    for member in [ada.member(), grace.member(), ASSISTANT] {
        change_settings(member, silent).await?;
    }

    app.job(ForgetMember::new(ada.member())).await.assert_succeeded();

    assert_eq!(settings_of(ada.member()).await?, MeetingSettings::default());
    assert_eq!(settings_of(grace.member()).await?, silent);
    assert_eq!(settings_of(ASSISTANT).await?, silent);
    Ok(())
}
