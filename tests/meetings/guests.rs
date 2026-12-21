//! Guests: a host hands out a signed link, a guest arrives through it and waits in the lobby, outside the room, until a
//! host lets them in or turns them away.

use laravel::broadcast;
use laravel::event;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ConsentChanged, GUEST_CONSENT_REQUIRED, GUEST_LINK_DURATION, GUEST_LINK_EXPIRED, GUEST_NAME_INVALID, GuestAnswered,
    GuestId, GuestName, GuestWaiting, MEETING_ENDED, MeetingAccount, MeetingId, NewMeeting, RECORDING_NOT_ALLOWED,
    TellMediaServer, admit, end, schedule, turn_away,
};
use serde_json::{Value, json};

use crate::common::{count, room_of};
use crate::web::{self, User, asked_about, send};

/// A meeting of Ada, an organizer, that lets guests in, and Ada.
pub async fn open_to_guests() -> laravel::Result<(User, MeetingId)> {
    let ada = User::organizer("Ada").await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Office hour")?).letting_guests_in(),
    )
    .await?;
    Ok((ada, meeting.id))
}

/// A meeting Ada hosts that lets guests in and may be recorded.
pub async fn open_to_guests_and_recording() -> laravel::Result<(User, MeetingId)> {
    let ada = User::organizer("Ada").await?;
    let office_hour = NewMeeting::titled(Title::parse("Office hour")?)
        .letting_guests_in()
        .allowing_recording();
    let meeting = schedule(ada.member(), office_hour).await?;
    Ok((ada, meeting.id))
}

/// The path and query of an absolute address the application signed.
pub fn path_of(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_scheme[after_scheme.find('/').unwrap()..].to_owned()
}

/// A guest link of `host` for the meeting `id`, as its path.
pub async fn link(app: &Application, host: &User, id: MeetingId, hours: Option<i64>) -> String {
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
pub async fn arrive(app: &Application, link: &str, name: &str) -> Value {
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

// Asking a host for a new link would be in vain once the meeting is over: the link that ran out says it ended.
#[laravel::test(app = web::create_app)]
async fn an_expired_link_to_a_meeting_that_is_over_says_it_ended(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, Some(1)).await;
    end(id, &ada).await?;

    app.travel(61.minutes());
    app.get(&link)
        .header("accept", "application/json")
        .await
        .assert_status(409)
        .assert_json_path("message", MEETING_ENDED);
    app.post(&link)
        .header("accept", "application/json")
        .json(json!({ "name": "Late", "consent": true }))
        .await
        .assert_status(409)
        .assert_json_path("message", MEETING_ENDED);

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

/// `path`, `/guests/{meeting}/{guest}…?…`, with the guest's segment swapped for `other`, its signature kept: the
/// meeting's segment stays when both ids are the same.
fn for_another_guest(path: &str, guest: i64, other: i64) -> String {
    let (route, query) = path.split_once('?').unwrap();
    let mut segments: Vec<&str> = route.split('/').collect();
    let at = segments.iter().position(|segment| *segment == "guests").unwrap() + 2;
    assert_eq!(segments[at], guest.to_string());
    let other = other.to_string();
    segments[at] = &other;
    format!("{}?{query}", segments.join("/"))
}

/// `path` with its signature changed.
fn with_changed_signature(path: &str) -> String {
    path.replacen("signature=", "signature=0", 1)
}

#[laravel::test(app = web::create_app)]
async fn a_guests_own_addresses_hold_only_for_them_and_only_for_their_time(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;
    let charles = arrive(&app, &link, "Charles").await;
    let dora = arrive(&app, &link, "Dora").await;
    let (guest, other) = (
        charles["guest"]["id"].as_i64().unwrap(),
        dora["guest"]["id"].as_i64().unwrap(),
    );
    admit(id, &ada, laravel_rust_meetings::GuestId::new(guest)).await?;
    let state = path_of(charles["state_url"].as_str().unwrap());
    let token = path_of(charles["token_url"].as_str().unwrap());
    let consents = path_of(charles["consents_url"].as_str().unwrap());
    let consent = json!({ "kind": "recording", "given": true });

    app.get(with_changed_signature(&state)).await.assert_status(403);
    app.get(for_another_guest(&state, guest, other))
        .await
        .assert_status(403);
    app.post(with_changed_signature(&token)).await.assert_status(403);
    app.post(for_another_guest(&token, guest, other))
        .await
        .assert_status(403);
    app.put(with_changed_signature(&consents))
        .json(consent.clone())
        .await
        .assert_status(403);
    app.put(for_another_guest(&consents, guest, other))
        .json(consent.clone())
        .await
        .assert_status(403);
    app.travel(13.hours());
    app.get(&state).await.assert_status(410);
    app.post(&token).await.assert_status(410);
    app.put(&consents).json(consent).await.assert_status(410);

    assert_eq!(count("meeting_consents").await?, 0);
    assert_eq!(asked_about(&room_of(id).await?), Vec::<String>::new());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_guest_gives_and_withdraws_a_consent_through_their_own_address(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests_and_recording().await?;
    let link = link(&app, &ada, id, None).await;
    let arrived = arrive(&app, &link, "Charles").await;
    let guest = arrived["guest"]["id"].as_i64().unwrap();
    let consents = path_of(arrived["consents_url"].as_str().unwrap());
    let put = |body: Value| app.put(&consents).header("accept", "application/json").json(body);
    let recording = || {
        laravel::db::table("meeting_consents")
            .filter(laravel::db::col("meeting_id").eq(id))
            .filter(laravel::db::col("attendee_kind").eq("guest"))
            .filter(laravel::db::col("attendee_id").eq(guest))
            .filter(laravel::db::col("kind").eq("recording"))
    };

    put(json!({ "kind": "recording", "given": true }))
        .await
        .assert_status(404);
    admit(id, &ada, laravel_rust_meetings::GuestId::new(guest)).await?;
    for (body, field) in [
        (json!({ "kind": "film", "given": true }), "kind"),
        (json!({ "given": true }), "kind"),
        (json!({ "kind": "recording" }), "given"),
    ] {
        put(body).await.assert_unprocessable().assert_invalid(&[field]);
    }
    assert_eq!(count("meeting_consents").await?, 0);

    put(json!({ "kind": "recording", "given": true }))
        .await
        .assert_no_content();
    let given: Option<laravel::time::Timestamp> = recording().value("given_at").await?;
    let withdrawn: Option<laravel::time::Timestamp> = recording().value("withdrawn_at").await?;
    assert!(given.is_some() && withdrawn.is_none());

    put(json!({ "kind": "recording", "given": false }))
        .await
        .assert_no_content();
    let withdrawn: Option<laravel::time::Timestamp> = recording().value("withdrawn_at").await?;
    assert!(withdrawn.is_some());
    assert_eq!(count("meeting_consents").await?, 1);
    Ok(())
}

// A meeting scheduled without recording keeps no consent to one: what the lobby sends is checked, not trusted. Saying
// no stays open.
#[laravel::test(app = web::create_app)]
async fn a_guest_consents_to_nothing_a_meeting_without_recording_could_keep(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let events = event::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;
    let given = || {
        laravel::db::table("meeting_consents")
            .filter(laravel::db::col("given_at").is_not_null())
            .count()
    };

    for field in ["recording", "transcript"] {
        let mut body = json!({ "name": "Eve", "consent": true });
        body[field] = json!(true);
        app.post(&link)
            .header("accept", "application/json")
            .json(body)
            .await
            .assert_unprocessable()
            .assert_json_path(&format!("errors.{field}.0"), RECORDING_NOT_ALLOWED);
    }
    assert_eq!(count("meeting_guests").await?, 0);
    assert_eq!(count("meeting_consents").await?, 0);
    events.assert_not_dispatched::<GuestWaiting>();

    let arrived = app
        .post(&link)
        .header("accept", "application/json")
        .json(json!({ "name": "Eve", "consent": true, "recording": false, "transcript": false }))
        .await;
    arrived.assert_created();
    let arrived = arrived.json();
    admit(id, &ada, GuestId::new(arrived["guest"]["id"].as_i64().unwrap())).await?;
    let consents = path_of(arrived["consents_url"].as_str().unwrap());
    let put = |kind: &str, given: bool| {
        app.put(&consents)
            .header("accept", "application/json")
            .json(json!({ "kind": kind, "given": given }))
    };
    for kind in ["recording", "transcript"] {
        put(kind, true)
            .await
            .assert_forbidden()
            .assert_json_path("message", RECORDING_NOT_ALLOWED);
        put(kind, false).await.assert_no_content();
    }
    assert_eq!(given().await?, 0);
    events.assert_not_dispatched_where::<ConsentChanged>(|changed| changed.given);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_host_lets_a_guest_in_and_turns_them_away_through_the_routes(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let (ada, id) = open_to_guests().await?;
    let grace = User::using("Grace").await?;
    laravel_rust_meetings::invite(id, &ada, &[grace.member()]).await?;
    let own_link = link(&app, &ada, id, None).await;
    let guest = arrive(&app, &own_link, "Charles").await["guest"]["id"]
        .as_i64()
        .unwrap();
    let (other_host, elsewhere) = open_to_guests().await?;
    let elsewhere_link = link(&app, &other_host, elsewhere, None).await;
    let stranger = arrive(&app, &elsewhere_link, "Mallory").await["guest"]["id"]
        .as_i64()
        .unwrap();
    let admission = |guest: i64| format!("/meetings/{id}/guests/{guest}/admission");
    let column = |name: &'static str| async move {
        laravel::db::table("meeting_guests")
            .filter(laravel::db::col("id").eq(guest))
            .value::<laravel::time::Timestamp>(name)
            .await
    };

    send(&app, "PUT", &admission(guest), Some(&grace), None)
        .await
        .assert_status(403);
    send(&app, "PUT", &admission(stranger), Some(&ada), None)
        .await
        .assert_status(404);
    send(&app, "PUT", &admission(guest + 1000), Some(&ada), None)
        .await
        .assert_status(404);
    assert!(column("admitted_at").await?.is_none());

    send(&app, "PUT", &admission(guest), Some(&ada), None)
        .await
        .assert_no_content();
    assert!(column("admitted_at").await?.is_some());
    queue.assert_nothing_pushed();

    send(&app, "DELETE", &admission(guest), Some(&grace), None)
        .await
        .assert_status(403);
    send(&app, "DELETE", &admission(stranger), Some(&ada), None)
        .await
        .assert_status(404);
    assert!(column("turned_away_at").await?.is_none());
    send(&app, "DELETE", &admission(guest), Some(&ada), None)
        .await
        .assert_no_content();
    assert!(column("turned_away_at").await?.is_some());
    queue.assert_pushed_where::<TellMediaServer>(|job| {
        job.removes()
            == Some(laravel_rust_meetings::Attendee::Guest(
                laravel_rust_meetings::GuestId::new(guest),
            ))
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_guest_link_leads_nowhere_once_guests_are_shut_out_or_the_meeting_ended(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;
    let arrival = json!({ "name": "Charles", "consent": true });

    laravel::db::table("meetings")
        .filter(laravel::db::col("id").eq(id))
        .update(laravel::db::values! { allows_guests: false })
        .await?;
    app.get(&link).await.assert_status(404);
    app.post(&link).json(arrival.clone()).await.assert_status(404);

    laravel::db::table("meetings")
        .filter(laravel::db::col("id").eq(id))
        .update(laravel::db::values! { allows_guests: true })
        .await?;
    laravel_rust_meetings::end(id, &ada).await?;
    app.post(&link).json(arrival).await.assert_status(409);

    assert_eq!(count("meeting_guests").await?, 0);
    Ok(())
}
