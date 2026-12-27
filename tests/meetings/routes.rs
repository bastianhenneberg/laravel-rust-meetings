//! Every route under `/meetings` for signed-in accounts: for guests, for accounts without the ability, for accounts
//! that don't take part, with input that doesn't pass, and when it does. The ability and the place in the meeting are
//! checked before the input is read.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    CALL_TO_ONESELF, LAST_HOST, LASTS_TOO_LONG, MEMBER_UNREACHABLE, MeetingAbility, MeetingAccount, MeetingId,
    NewMeeting, ONLY_HOSTS, STARTS_TOO_LATE, call, schedule, start_huddle,
};
use serde_json::{Value, json};

use crate::common::{count, group_of, meeting_column, participant_column};
use crate::web::{self, ASSISTANT, User, send};

/// A route: its method, its path, the ability it needs besides using meetings, whether only who takes part in the
/// meeting may call it, and a body that doesn't pass.
struct Route {
    method: &'static str,
    path: String,
    ability: MeetingAbility,
    takes_part: bool,
    invalid: Option<Value>,
}

fn route(method: &'static str, path: String, takes_part: bool, invalid: Option<Value>) -> Route {
    Route {
        method,
        path,
        ability: MeetingAbility::Use,
        takes_part,
        invalid,
    }
}

/// Every route, for the meeting `m`.
fn every_route(m: MeetingId) -> Vec<Route> {
    let routes = vec![
        route("GET", "/meetings".into(), false, None),
        Route {
            ability: MeetingAbility::Schedule,
            ..route("POST", "/meetings".into(), false, Some(json!({ "title": "" })))
        },
        route("POST", "/meetings/huddles".into(), false, Some(json!({}))),
        route(
            "POST",
            "/meetings/calls".into(),
            false,
            Some(json!({ "member": "x:1" })),
        ),
        route("GET", "/meetings/calls".into(), false, None),
        route("POST", "/meetings/calls/seen".into(), false, None),
        route("GET", "/meetings/settings".into(), false, None),
        route("PUT", "/meetings/settings".into(), false, Some(json!({}))),
        route("GET", "/meetings/people?q=%20".into(), false, None),
        route("GET", format!("/meetings/{m}"), true, None),
        route("POST", format!("/meetings/{m}/token"), true, None),
        route(
            "PUT",
            format!("/meetings/{m}/answer"),
            true,
            Some(json!({ "answer": "maybe" })),
        ),
        route(
            "POST",
            format!("/meetings/{m}/participants"),
            true,
            Some(json!({ "members": ["x:1"] })),
        ),
        route("DELETE", format!("/meetings/{m}/participants/p:999999"), true, None),
        Route {
            ability: MeetingAbility::Chat,
            ..route(
                "POST",
                format!("/meetings/{m}/messages"),
                true,
                Some(json!({ "body": "" })),
            )
        },
        route("POST", format!("/meetings/{m}/hang-up"), true, None),
        route("POST", format!("/meetings/{m}/end"), true, None),
        Route {
            ability: MeetingAbility::InviteGuests,
            ..route(
                "POST",
                format!("/meetings/{m}/guest-link"),
                true,
                Some(json!({ "valid_for_hours": 0 })),
            )
        },
        Route {
            ability: MeetingAbility::Record,
            ..route("POST", format!("/meetings/{m}/recording"), true, None)
        },
        route("DELETE", format!("/meetings/{m}/recording"), true, None),
        route("GET", format!("/meetings/{m}/guests"), true, None),
        route("PUT", format!("/meetings/{m}/guests/1/admission"), true, None),
        route("DELETE", format!("/meetings/{m}/guests/1/admission"), true, None),
        route("PUT", format!("/meetings/{m}/consents/recording"), true, None),
        route("DELETE", format!("/meetings/{m}/consents/recording"), true, None),
        route(
            "DELETE",
            format!("/meetings/{m}/participants/p:1/consents/recording"),
            true,
            None,
        ),
        route(
            "DELETE",
            format!("/meetings/{m}/guests/1/consents/recording"),
            true,
            None,
        ),
        route("GET", format!("/meetings/{m}/recordings"), true, None),
        route("GET", format!("/meetings/{m}/recordings/1/audio"), true, None),
        route("DELETE", format!("/meetings/{m}/recordings/1"), true, None),
        route("GET", "/meetings/recordings".into(), false, None),
    ];
    #[cfg(feature = "ui")]
    let routes = routes
        .into_iter()
        .chain([route("GET", format!("/meetings/{m}/room"), true, None)])
        .collect();
    routes
}

/// A meeting Ada hosts, open to guests.
async fn hosted_by(ada: &User) -> laravel::Result<MeetingId> {
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).letting_guests_in(),
    )
    .await?;
    Ok(meeting.id)
}

#[laravel::test(app = web::create_app)]
async fn a_guest_is_turned_away_everywhere(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let m = hosted_by(&ada).await?;

    for route in every_route(m) {
        send(&app, route.method, &route.path, None, route.invalid)
            .await
            .assert_status(401);
    }
    assert_eq!(count("meeting_participants").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_account_that_may_not_use_meetings_is_refused_everywhere(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let m = hosted_by(&ada).await?;
    db::table("users")
        .filter(col("id").eq(ada.id))
        .update(laravel::db::values! { abilities: "Schedule,InviteGuests" })
        .await?;

    for route in every_route(m) {
        send(&app, route.method, &route.path, Some(&ada), route.invalid)
            .await
            .assert_status(403);
    }
    assert_eq!(meeting_column::<Timestamp>(m, "ended_at").await?, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_route_with_an_ability_of_its_own_takes_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::may_do("Ada", &[MeetingAbility::Use]).await?;
    let organizer = User::organizer("Organizer").await?;
    let m = hosted_by(&organizer).await?;

    for route in every_route(m) {
        if route.ability != MeetingAbility::Use {
            let answer = send(&app, route.method, &route.path, Some(&ada), route.invalid).await;
            assert_eq!(
                answer.status(),
                StatusCode::FORBIDDEN,
                "{} {}",
                route.method,
                route.path
            );
        }
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_doesnt_take_part_hears_not_found_before_their_input_is_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let outsider = User::recorder("Outsider").await?;
    let m = hosted_by(&ada).await?;

    for route in every_route(m).into_iter().filter(|route| route.takes_part) {
        let answer = send(&app, route.method, &route.path, Some(&outsider), route.invalid).await;
        assert_eq!(
            answer.status(),
            StatusCode::NOT_FOUND,
            "{} {}",
            route.method,
            route.path
        );
    }
    assert_eq!(count("meeting_participants").await?, 1);
    Ok(())
}

// A slip in the year is refused at its field: a start at most twelve months ahead, an end at most a day after it.
#[laravel::test(app = web::create_app)]
async fn a_time_beyond_the_limits_is_refused_at_its_field(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let soon = (Timestamp::now() + 1.hours()).to_string();

    for (body, field, message) in [
        (
            json!({ "title": "Review", "starts_at": "2207-01-01T10:00:00Z" }),
            "starts_at",
            STARTS_TOO_LATE,
        ),
        (
            json!({ "title": "Review", "starts_at": soon, "ends_at": "2207-01-01T10:00:00Z" }),
            "ends_at",
            LASTS_TOO_LONG,
        ),
    ] {
        send(&app, "POST", "/meetings", Some(&ada), Some(body))
            .await
            .assert_unprocessable()
            .assert_json_path(&format!("errors.{field}.0"), message);
    }
    assert_eq!(count("meetings").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn input_that_doesnt_pass_is_refused_with_its_field(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let barred = User::may_do("Barred", &[]).await?;
    let m = hosted_by(&ada).await?;

    let invalid = [
        ("POST", "/meetings".to_owned(), json!({}), "title"),
        (
            "POST",
            "/meetings".to_owned(),
            json!({ "title": "x".repeat(121) }),
            "title",
        ),
        (
            "POST",
            "/meetings".to_owned(),
            json!({ "title": "Review", "members": [barred.member().to_string()] }),
            "members",
        ),
        (
            "POST",
            "/meetings".to_owned(),
            json!({ "title": "Review", "context_kind": "project" }),
            "context_id",
        ),
        (
            "POST",
            "/meetings".to_owned(),
            json!({ "title": "Review", "context_kind": "Project!", "context_id": 1 }),
            "context_kind",
        ),
        ("POST", "/meetings/huddles".to_owned(), json!({}), "conversation"),
        (
            "POST",
            "/meetings/calls".to_owned(),
            json!({ "member": "x:1" }),
            "member",
        ),
        (
            "POST",
            "/meetings/calls".to_owned(),
            json!({ "member": barred.member().to_string() }),
            "member",
        ),
        (
            "POST",
            "/meetings/calls".to_owned(),
            json!({ "member": ada.member().to_string() }),
            "member",
        ),
        (
            "PUT",
            format!("/meetings/{m}/answer"),
            json!({ "answer": "maybe" }),
            "answer",
        ),
        (
            "POST",
            format!("/meetings/{m}/participants"),
            json!({ "members": ["x:1"] }),
            "members",
        ),
        (
            "POST",
            format!("/meetings/{m}/guest-link"),
            json!({ "valid_for_hours": 0 }),
            "valid_for_hours",
        ),
    ];
    for (method, path, body, field) in invalid {
        send(&app, method, &path, Some(&ada), Some(body))
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    send(
        &app,
        "POST",
        "/meetings/calls",
        Some(&ada),
        Some(json!({ "member": barred.member().to_string() })),
    )
    .await
    .assert_json_path("errors.member.0", MEMBER_UNREACHABLE);
    send(
        &app,
        "POST",
        "/meetings/calls",
        Some(&ada),
        Some(json!({ "member": ada.member().to_string() })),
    )
    .await
    .assert_json_path("errors.member.0", CALL_TO_ONESELF);
    assert_eq!(count("meetings").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn each_route_does_what_it_says(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;

    let created = send(
        &app,
        "POST",
        "/meetings",
        Some(&ada),
        Some(json!({ "title": "Review", "members": [grace.member().to_string(), "a:1"], "allows_guests": true })),
    )
    .await;
    created.assert_created().assert_json_path("kind", "scheduled");
    let m = MeetingId::new(created.json()["id"].as_i64().unwrap());
    assert_eq!(
        participant_column::<String>(m, ASSISTANT, "role").await?,
        Some("member".to_owned())
    );

    send(&app, "GET", "/meetings", Some(&grace), None)
        .await
        .assert_ok()
        .assert_json_path("0.id", m.get());
    send(&app, "GET", &format!("/meetings/{m}"), Some(&grace), None)
        .await
        .assert_ok()
        .assert_json_path("role", "member")
        .assert_json_path("guests", Value::Null);
    assert!(meeting_column::<Timestamp>(m, "started_at").await?.is_none());
    send(&app, "POST", &format!("/meetings/{m}/token"), Some(&grace), None)
        .await
        .assert_ok()
        .assert_json_path("url", "wss://media.test");
    assert!(meeting_column::<Timestamp>(m, "started_at").await?.is_some());
    let alan = User::using("Alan").await?;
    send(
        &app,
        "POST",
        &format!("/meetings/{m}/participants"),
        Some(&ada),
        Some(json!({ "members": [alan.member().to_string()] })),
    )
    .await
    .assert_ok()
    .assert_json_path("invited.0", json!({ "kind": "person", "id": alan.id }));
    send(
        &app,
        "DELETE",
        &format!("/meetings/{m}/participants/{}", alan.member()),
        Some(&ada),
        None,
    )
    .await
    .assert_no_content();
    send(&app, "GET", &format!("/meetings/{m}/guests"), Some(&ada), None)
        .await
        .assert_ok()
        .assert_json_path("guests", json!([]));
    send(
        &app,
        "POST",
        &format!("/meetings/{m}/guest-link"),
        Some(&ada),
        Some(json!({})),
    )
    .await
    .assert_ok();
    send(&app, "POST", &format!("/meetings/{m}/end"), Some(&ada), None)
        .await
        .assert_no_content();

    assert!(meeting_column::<Timestamp>(m, "ended_at").await?.is_some());
    assert_eq!(participant_column::<String>(m, alan.member(), "role").await?, None);
    queue.assert_pushed_times::<laravel_rust_meetings::TellMediaServer>(2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_participant_writes_in_the_meetings_chat_until_it_ends(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let review = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?;
    let path = format!("/meetings/{}/messages", review.id);

    for invalid in [json!({}), json!({ "body": " " }), json!({ "body": "x".repeat(8_001) })] {
        send(&app, "POST", &path, Some(&grace), Some(invalid))
            .await
            .assert_unprocessable()
            .assert_invalid(&["body"]);
    }
    send(&app, "POST", &path, Some(&grace), Some(json!({ "body": "Agenda?" })))
        .await
        .assert_created()
        .assert_json_path("conversation_id", review.conversation_id.unwrap().get());
    send(&app, "POST", &format!("/meetings/{}/end", review.id), Some(&ada), None)
        .await
        .assert_no_content();
    send(&app, "POST", &path, Some(&grace), Some(json!({ "body": "Too late" })))
        .await
        .assert_status(409);

    assert_eq!(count("chat_messages").await?, 1);
    assert_eq!(count("chat_conversations").await?, 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_huddle_and_a_call_start_from_their_routes(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;

    send(
        &app,
        "POST",
        "/meetings/huddles",
        Some(&ada),
        Some(json!({ "conversation": conversation.get() })),
    )
    .await
    .assert_created()
    .assert_json_path("is_new", true);
    send(
        &app,
        "POST",
        "/meetings/huddles",
        Some(&grace),
        Some(json!({ "conversation": conversation.get() })),
    )
    .await
    .assert_ok()
    .assert_json_path("is_new", false);
    let called = send(
        &app,
        "POST",
        "/meetings/calls",
        Some(&ada),
        Some(json!({ "member": "a:1" })),
    )
    .await;
    called.assert_created().assert_json_path("kind", "call");
    let id = MeetingId::new(called.json()["id"].as_i64().unwrap());

    let other = call(grace.member(), ada.member()).await?;
    send(
        &app,
        "PUT",
        &format!("/meetings/{}/answer", other.id),
        Some(&ada),
        Some(json!({ "answer": "decline" })),
    )
    .await
    .assert_no_content();

    assert_eq!(
        participant_column::<String>(id, ASSISTANT, "call_state").await?,
        Some("ringing".to_owned())
    );
    assert_eq!(
        participant_column::<String>(other.id, ada.member(), "call_state").await?,
        Some("declined".to_owned())
    );
    assert_eq!(count("meetings").await?, 3);
    Ok(())
}

// The list's shelf comes from the query: the huddles that run in the account's conversations are on `running`, which it
// may join, and the open meetings stay on the open shelf.
#[laravel::test(app = web::create_app)]
async fn the_list_shows_the_shelf_the_query_names(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let m = hosted_by(&ada).await?;
    let conversation = crate::common::group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting.id;

    send(&app, "GET", "/meetings?shelf=running", Some(&grace), None)
        .await
        .assert_ok()
        .assert_json_path("0.id", huddle.get())
        .assert_json_count(1);
    send(&app, "GET", "/meetings?shelf=open", Some(&ada), None)
        .await
        .assert_ok()
        .assert_json_count(2)
        .assert_json_path("1.id", m.get());
    send(&app, "GET", "/meetings?shelf=past", Some(&ada), None)
        .await
        .assert_ok()
        .assert_json_count(0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_list_reads_a_query_it_cant_use_as_none_and_a_path_without_a_member_finds_nothing(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let m = hosted_by(&ada).await?;

    // Query structs are lenient in the framework: a value that doesn't decode falls back to its default.
    for query in ["shelf=maybe", "before=abc", "shelf=maybe&before=abc"] {
        send(&app, "GET", &format!("/meetings?{query}"), Some(&ada), None)
            .await
            .assert_ok()
            .assert_json_path("0.id", m.get());
    }
    send(
        &app,
        "DELETE",
        &format!("/meetings/{m}/participants/x:1"),
        Some(&ada),
        None,
    )
    .await
    .assert_status(404);
    assert_eq!(
        participant_column::<String>(m, ada.member(), "role").await?,
        Some("host".to_owned())
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_participant_leaves_and_only_a_host_takes_out_another(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let stranger = User::using("Alan").await?;
    let m = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?
    .id;
    let place = |user: &User| format!("/meetings/{m}/participants/{}", user.member());

    send(&app, "DELETE", &place(&grace), None, None)
        .await
        .assert_status(401);
    send(&app, "DELETE", &place(&grace), Some(&stranger), None)
        .await
        .assert_status(404);
    send(&app, "DELETE", &place(&ada), Some(&grace), None)
        .await
        .assert_status(403)
        .assert_json_path("message", ONLY_HOSTS);
    send(&app, "DELETE", &place(&ada), Some(&ada), None)
        .await
        .assert_status(403)
        .assert_json_path("message", LAST_HOST);
    assert_eq!(count("meeting_participants").await?, 2);

    send(&app, "DELETE", &place(&grace), Some(&grace), None)
        .await
        .assert_no_content();
    assert_eq!(participant_column::<String>(m, grace.member(), "role").await?, None);
    assert_eq!(
        participant_column::<String>(m, ada.member(), "role").await?,
        Some("host".to_owned())
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_host_alone_in_a_planned_meeting_leaves_it_open(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let m = hosted_by(&ada).await?;

    send(
        &app,
        "DELETE",
        &format!("/meetings/{m}/participants/{}", ada.member()),
        Some(&ada),
        None,
    )
    .await
    .assert_no_content();

    assert_eq!(count("meeting_participants").await?, 0);
    assert_eq!(meeting_column::<Timestamp>(m, "ended_at").await?, None);
    Ok(())
}

/// The pages show the reason of a refusal as it comes, and leave out the framework's word for one without any:
/// `WITHOUT_A_REASON` in `i18n.ts`.
#[laravel::test(app = web::create_app)]
async fn a_refusal_without_a_reason_comes_with_the_word_the_pages_leave_out(app: Application) -> laravel::Result<()> {
    let stranger = User::may_do("Alan", &[]).await?;

    send(&app, "GET", "/meetings", Some(&stranger), None)
        .await
        .assert_status(403)
        .assert_json_path("message", "Forbidden");
    send(&app, "GET", "/meetings/guests/1?signature=wrong", None, None)
        .await
        .assert_status(403)
        .assert_json_path("message", "Forbidden");
    Ok(())
}
