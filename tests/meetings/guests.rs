//! Guests: a host hands out a signed link, a guest arrives through it and waits in the lobby, outside the room, until a
//! host lets them in or turns them away.

use laravel::broadcast;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    GUEST_CONSENT_REQUIRED, GUEST_LINK_DURATION, GUEST_LINK_EXPIRED, GUEST_NAME_INVALID, GuestAnswered, GuestName,
    GuestWaiting, MeetingAccount, MeetingId, NewMeeting, TellMediaServer, admit, schedule, turn_away,
};
use serde_json::{Value, json};

use crate::common::{count, room_of};
use crate::web::{self, User, asked_about, send};

/// A meeting of Ada, an organizer, that lets guests in, and Ada.
async fn open_to_guests() -> laravel::Result<(User, MeetingId)> {
    let ada = User::organizer("Ada").await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Office hour")?).letting_guests_in(),
    )
    .await?;
    Ok((ada, meeting.id))
}

/// The path and query of an absolute address the application signed.
fn path_of(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_scheme[after_scheme.find('/').unwrap()..].to_owned()
}

/// A guest link of `host` for the meeting `id`, as its path.
async fn link(app: &Application, host: &User, id: MeetingId, hours: Option<i64>) -> String {
    let body = hours.map_or_else(|| json!({}), |hours| json!({ "valid_for_hours": hours }));
    let answer = send(
        app,
        "POST",
        &format!("/meetings/{id}/guest-link"),
        Some(host),
        Some(body),
    )
    .await;
    answer.assert_ok();
    path_of(answer.json()["url"].as_str().unwrap())
}

/// A guest called `name` arrives through `link`; their own addresses, as paths.
async fn arrive(app: &Application, link: &str, name: &str) -> Value {
    let answer = app
        .post(link)
        .header("accept", "application/json")
        .json(json!({ "name": name, "consent": true }))
        .await;
    answer.assert_created();
    answer.json()
}

#[laravel::test(app = web::create_app)]
async fn a_guest_waits_until_a_host_lets_them_in_and_only_then_gets_a_token(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;

    app.get(&link)
        .header("accept", "application/json")
        .await
        .assert_ok()
        .assert_json_path("title", "Office hour");
    let arrived = arrive(&app, &link, "  Charles Babbage ").await;
    let state = path_of(arrived["state_url"].as_str().unwrap());
    let token = path_of(arrived["token_url"].as_str().unwrap());
    let guest = laravel_rust_meetings::GuestId::new(arrived["guest"]["id"].as_i64().unwrap());

    assert_eq!(arrived["guest"]["name"], "Charles Babbage");
    app.get(&state).await.assert_ok().assert_json_path("state", "waiting");
    app.post(&token).await.assert_status(409);
    admit(id, &ada, guest).await?;
    admit(id, &ada, guest).await?;
    app.get(&state).await.assert_ok().assert_json_path("state", "admitted");
    let joined = app.post(&token).await;
    joined
        .assert_ok()
        .assert_json_path("attendee", format!("g:{}", guest.get()));

    let room = room_of(id).await?;
    assert_eq!(
        asked_about(&room),
        [format!("token {room} g:{} publish=2", guest.get())]
    );
    broadcasts.assert_broadcasted_where::<GuestWaiting>(|event| {
        event.channels == [format!("private-meetings.members.person.{}", ada.id)]
            && event.payload["guest"]["name"] == "Charles Babbage"
    });
    broadcasts.assert_broadcasted_times::<GuestAnswered>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_guest_turned_away_is_taken_out_and_gets_no_token(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;
    let arrived = arrive(&app, &link, "Mallory").await;
    let guest = laravel_rust_meetings::GuestId::new(arrived["guest"]["id"].as_i64().unwrap());
    admit(id, &ada, guest).await?;

    turn_away(id, &ada, guest).await?;
    turn_away(id, &ada, guest).await?;
    let again = admit(id, &ada, guest).await.unwrap_err();

    assert_eq!(again.status(), StatusCode::CONFLICT);
    app.post(path_of(arrived["token_url"].as_str().unwrap()))
        .await
        .assert_status(403);
    app.get(path_of(arrived["state_url"].as_str().unwrap()))
        .await
        .assert_json_path("state", "turned_away");
    queue.assert_pushed_times::<TellMediaServer>(1);
    queue.assert_pushed_where::<TellMediaServer>(|job| !job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_expired_link_answers_gone_and_a_changed_one_forbidden(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, Some(1)).await;
    let other = MeetingId::new(id.get() + 1);
    let changed = link.replacen(&format!("/guests/{id}"), &format!("/guests/{other}"), 1);

    app.get(&changed).await.assert_status(403);
    app.get("/meetings/guests/1").await.assert_status(403);
    app.travel(61.minutes());
    app.get(&link)
        .header("accept", "application/json")
        .await
        .assert_status(410)
        .assert_json_path("message", GUEST_LINK_EXPIRED);
    app.post(&link)
        .json(json!({ "name": "Late", "consent": true }))
        .await
        .assert_status(410);

    assert_eq!(count("meeting_guests").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_guest_gives_a_name_and_confirms_the_privacy_notice(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;

    for (body, field) in [
        (json!({ "name": "", "consent": true }), "name"),
        (json!({ "name": "x".repeat(81), "consent": true }), "name"),
        (json!({ "name": "Eve\u{202E}", "consent": true }), "name"),
        (json!({ "name": "Eve" }), "consent"),
        (json!({ "name": "Eve", "consent": false }), "consent"),
    ] {
        app.post(&link)
            .header("accept", "application/json")
            .json(body)
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    app.post(&link)
        .header("accept", "application/json")
        .json(json!({ "name": "Eve", "consent": false }))
        .await
        .assert_json_path("errors.consent.0", GUEST_CONSENT_REQUIRED);
    assert_eq!(GuestName::parse("\u{7}").unwrap_err().to_string(), GUEST_NAME_INVALID);
    assert_eq!(count("meeting_guests").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_a_host_hands_out_links_and_only_for_a_meeting_open_to_guests(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let closed = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Closed")?).with_members([grace.member()]),
    )
    .await?;
    let (host, open) = open_to_guests().await?;
    let path = |id: MeetingId| format!("/meetings/{id}/guest-link");

    send(&app, "POST", &path(closed.id), Some(&grace), Some(json!({})))
        .await
        .assert_status(403);
    send(&app, "POST", &path(closed.id), Some(&ada), Some(json!({})))
        .await
        .assert_status(403);
    send(&app, "POST", &path(open), Some(&grace), Some(json!({})))
        .await
        .assert_status(404);
    for hours in [0, 169] {
        send(
            &app,
            "POST",
            &path(open),
            Some(&host),
            Some(json!({ "valid_for_hours": hours })),
        )
        .await
        .assert_unprocessable()
        .assert_json_path("errors.valid_for_hours.0", GUEST_LINK_DURATION);
    }
    Ok(())
}
