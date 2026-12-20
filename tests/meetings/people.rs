//! Finding whom to invite by name: with the right to use meetings, not the chat's; only people and agents the person
//! may invite, never themselves, at most twenty, and nothing for text that is no name.

use laravel::broadcast;
use laravel::db::col;
use laravel::testing::prelude::*;
use laravel_rust_meetings::{MeetingAccount, NAME_SEARCH_INVALID, PEOPLE_FOUND};
use serde_json::{Value, json};

use crate::common::count;
use crate::web::{self, ASSISTANT, User, send};

/// The people found for `q` by `user`, as the page reads them.
async fn found(app: &Application, user: &User, q: &str) -> Value {
    send(app, "GET", &format!("/meetings/people?q={q}"), Some(user), None)
        .await
        .assert_ok()
        .json()
}

// The search the field "Invite" asks belongs to meetings: who may schedule without the chat finds whom they may invite.
#[laravel::test(app = web::create_app)]
async fn who_may_meet_without_the_chat_finds_whom_they_may_invite(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer_without_chat("Ada").await?;
    let grace = User::using("Grace").await?;
    User::may_do("Gregor", &[]).await?;
    User::organizer_without_chat("Greta").await?;

    send(&app, "GET", "/chat/people?q=Gr", Some(&ada), None)
        .await
        .assert_status(403);
    let greta = User::query().filter(col("name").eq("Greta")).first().await?.unwrap();
    assert_eq!(
        found(&app, &ada, "Gr").await,
        json!([
            { "member": grace.member(), "name": "Grace", "avatar_url": null },
            { "member": greta.member(), "name": "Greta", "avatar_url": null },
        ])
    );
    User::using("Assistant").await?;
    assert_eq!(
        found(&app, &ada, "Assist").await,
        json!([{ "member": ASSISTANT, "name": "Assistant", "avatar_url": null }])
    );
    send(
        &app,
        "POST",
        "/meetings",
        Some(&ada),
        Some(json!({ "title": "Review", "members": [grace.member().to_string()] })),
    )
    .await
    .assert_created();
    assert_eq!(count("meeting_participants").await?, 2);
    Ok(())
}

// Nobody finds themselves, nor whom they may not invite: an account without the right to use meetings is not found,
// however its name matches.
#[laravel::test(app = web::create_app)]
async fn a_search_shows_neither_oneself_nor_whom_one_may_not_invite(app: Application) -> laravel::Result<()> {
    let ada = User::organizer_without_chat("Ada").await?;
    User::may_do("Adam", &[]).await?;

    assert_eq!(found(&app, &ada, "Ad").await, json!([]));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_search_finds_at_most_twenty_by_name(app: Application) -> laravel::Result<()> {
    let ada = User::organizer_without_chat("Ada").await?;
    for n in 0..25 {
        User::using(&format!("Member {n:02}")).await?;
    }

    let names: Vec<String> = found(&app, &ada, "Member")
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|person| person["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), PEOPLE_FOUND);
    assert_eq!(names[0], "Member 00");
    assert_eq!(names[19], "Member 19");
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn text_that_is_no_name_is_refused_at_q(app: Application) -> laravel::Result<()> {
    let ada = User::organizer_without_chat("Ada").await?;
    User::using("Grace").await?;

    for q in ["", "%20%20", &"a".repeat(101), "Gr%07", "Gr%E2%80%AE"] {
        send(&app, "GET", &format!("/meetings/people?q={q}"), Some(&ada), None)
            .await
            .assert_unprocessable()
            .assert_json_path("errors.q.0", NAME_SEARCH_INVALID);
    }
    assert_eq!(found(&app, &ada, "G").await.as_array().unwrap().len(), 1);
    Ok(())
}

// The search asks again for each pause in typing; a hundred and twenty a minute are enough for that, not for more.
// The clock stands still: the limit gives a search back every half second, so a slow run would find one more.
#[laravel::test(app = web::create_app)]
async fn searching_is_limited_to_a_hundred_and_twenty_a_minute(app: Application) -> laravel::Result<()> {
    let ada = User::organizer_without_chat("Ada").await?;

    app.freeze_time();
    for _ in 0..120 {
        found(&app, &ada, "Gr").await;
    }
    send(&app, "GET", "/meetings/people?q=Gr", Some(&ada), None)
        .await
        .assert_status(429);
    app.travel(61.seconds());
    found(&app, &ada, "Gr").await;
    Ok(())
}
