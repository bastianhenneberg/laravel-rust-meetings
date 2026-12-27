//! The meetings' pages of the `ui` feature: what each shows the reader, in how many statements, and the chat beside
//! the room. Who may not, or doesn't take part, are the routes' tests; the same routes answer JSON there.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    MeetingAbility, MeetingAccount, NewMeeting, call, end, join, schedule, start_huddle, unseen_missed_calls,
};
use serde_json::{Value, json};

use crate::guests::{link, open_to_guests};
use crate::kept::Kept;
use crate::measuring::{recording, taken};
use crate::web::{self, User};

fn person(user: &User) -> Value {
    json!({ "kind": "person", "id": user.id })
}

/// The types the pages read their props from, as `wayfinder:generate` writes them into an application: checked in at
/// `resources/js/wayfinder`, so the pages are type-checked here. `MEETINGS_BLESS=1` writes them anew.
#[laravel::test(app = web::create_app)]
async fn the_types_of_the_pages_are_current(app: Application) -> laravel::Result<()> {
    let command = if std::env::var_os("MEETINGS_BLESS").is_some() {
        "wayfinder:generate"
    } else {
        "wayfinder:generate --check"
    };

    app.command(command).await.assert_successful();
    Ok(())
}

// The list names who created each meeting and offers what the reader may do; three statements however many meetings:
// the page, and the names the application reads in one go. A huddle the reader isn't in yet runs on its own shelf.
#[laravel::test(app = web::create_app)]
async fn the_list_shows_the_shelf_with_who_created_each(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    for _ in 0..20 {
        schedule(
            ada.member(),
            NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
        )
        .await?;
    }
    let huddle = start_huddle(crate::common::group_of(&ada, &[&grace]).await?, grace.member())
        .await?
        .meeting;
    let statements = recording();

    app.get("/meetings")
        .acting_as(&grace)
        .await
        .assert_inertia()
        .component("vendor/meetings/Index")
        .equals("me", person(&grace))
        .equals("shelf", "open")
        .has_count("meetings", 21)
        .equals("meetings.0.id", huddle.id.get())
        .equals("meetings.0.kind", "instant")
        .equals("meetings.1.title", "Review")
        .has_count("people", 2)
        .contains(
            "people",
            json!({ "member": person(&ada), "name": "Ada", "avatar_url": null }),
        )
        .equals("abilities", json!(["chat"]))
        .equals("people_url", "http://localhost/meetings/people")
        .equals("base", "http://localhost/meetings")
        .etc();
    let reading = taken(&statements);
    app.get("/meetings?shelf=running")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals("shelf", "running")
        .has_count("meetings", 1)
        .equals("meetings.0.id", huddle.id.get())
        .equals("abilities", json!(["schedule", "invite_guests", "chat"]))
        .etc();

    assert!(reading <= 3, "{reading} statements");
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_calls_name_the_other_one_and_say_which_are_new(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let missed = call(ada.member(), grace.member()).await?;
    end(missed.id, &ada).await?;
    let statements = recording();

    app.get("/meetings/calls")
        .acting_as(&grace)
        .await
        .assert_inertia()
        .component("vendor/meetings/Calls")
        .equals("me", person(&grace))
        .has_count("calls", 1)
        .equals("calls.0.meeting_id", missed.id.get())
        .equals("calls.0.direction", "incoming")
        .equals("calls.0.other", person(&ada))
        .equals("calls.0.outcome", "missed")
        .equals("calls.0.is_unseen", true)
        .equals(
            "people",
            json!([{ "member": person(&ada), "name": "Ada", "avatar_url": null }]),
        )
        .equals("more", false)
        .equals("settings", json!({ "ring_sound": true }))
        .equals("people_url", "http://localhost/meetings/people")
        .equals("base", "http://localhost/meetings")
        .etc();
    let reading = taken(&statements);

    assert!(reading <= 4, "{reading} statements");
    assert_eq!(
        unseen_missed_calls(grace.member()).await?,
        1,
        "opening the page changes nothing by itself"
    );
    Ok(())
}

// Who may record is offered it only on a media server that can.
#[laravel::test(app = web::create_app)]
async fn recording_is_offered_to_who_may(app: Application) -> laravel::Result<()> {
    offers(&app, json!(["schedule", "invite_guests", "record", "chat"])).await
}

#[laravel::test(app = web::create_app_that_cant_record)]
async fn recording_is_offered_to_nobody_without_a_service_for_it(app: Application) -> laravel::Result<()> {
    offers(&app, json!(["schedule", "invite_guests", "chat"])).await
}

#[laravel::test(app = web::create_app_that_keeps_nothing)]
async fn recording_is_offered_to_nobody_without_a_place_to_keep_it(app: Application) -> laravel::Result<()> {
    offers(&app, json!(["schedule", "invite_guests", "chat"])).await
}

async fn offers(app: &Application, abilities: Value) -> laravel::Result<()> {
    let ada = User::recorder("Ada").await?;
    app.get("/meetings")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals("abilities", abilities)
        .etc();
    Ok(())
}

// Before the room, a participant sees the meeting with its participants by name; a host sees its guests, a member
// none.
#[laravel::test(app = web::create_app)]
async fn a_meeting_shows_its_participants_by_name_and_its_guests_to_a_host(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let grace = User::using("Grace").await?;
    laravel_rust_meetings::invite(id, &ada, &[grace.member()]).await?;
    let statements = recording();

    app.get(format!("/meetings/{id}"))
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/meetings/Show")
        .equals("present.meeting.title", "Office hour")
        .equals("present.role", "host")
        .equals("present.guests", json!([]))
        .has_count("present.participants", 2)
        .has_count("people", 2)
        .contains(
            "people",
            json!({ "member": person(&grace), "name": "Grace", "avatar_url": null }),
        )
        .equals("abilities", json!(["schedule", "invite_guests", "chat"]))
        .equals("privacy_notice_url", "https://example.com/privacy")
        .etc();
    let reading = taken(&statements);
    app.get(format!("/meetings/{id}"))
        .acting_as(&grace)
        .await
        .assert_inertia()
        .equals("present.role", "member")
        .equals("present.guests", Value::Null)
        .etc();
    app.get(format!("/meetings/{id}"))
        .acting_as(&User::using("Alan").await?)
        .await
        .assert_not_found();

    assert!(reading <= 6, "{reading} statements");
    Ok(())
}

// The room comes at once, and the meeting's chat right after it: the group of its participants, with its newest
// messages. A meeting that ended has no room any more.
#[laravel::test(app = web::create_app)]
async fn the_room_brings_the_meetings_chat_right_after_the_page(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?;
    let conversation = meeting.conversation_id.unwrap();
    laravel_rust_chat::send(
        conversation,
        grace.member(),
        laravel_rust_chat::NewMessage::text(laravel_rust_chat::Body::parse("Agenda?")?),
    )
    .await?;
    let id = meeting.id;

    let page = app
        .get(format!("/meetings/{id}/room"))
        .acting_as(&grace)
        .await
        .assert_inertia();
    page.component("vendor/meetings/Room")
        .equals("present.meeting.id", id.get())
        .deferred("default", &["chat"])
        .missing("chat")
        .etc();
    page.load_deferred_props()
        .await
        .equals("chat.opened.conversation.id", conversation.get())
        .equals("chat.opened.messages.messages.0.body", "Agenda?")
        .equals("chat.me.member", person(&grace))
        .equals("chat.base", "http://localhost/chat")
        .etc();

    Ok(())
}

// The room of a meeting that ended, from a tab left open, a reload or a bookmark, sends a member to the meeting's page,
// which says that it ended; Inertia follows the redirect within its request. Who isn't in the meeting still finds
// nothing there.
#[laravel::test(app = web::create_app)]
async fn the_room_of_a_meeting_that_ended_sends_a_member_to_the_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?
    .id;
    join(id, &ada).await?;
    end(id, &ada).await?;

    app.get(format!("/meetings/{id}/room"))
        .acting_as(&grace)
        .await
        .assert_redirect_to(format!("/meetings/{id}"));
    app.get(format!("/meetings/{id}/room"))
        .acting_as(&grace)
        .header("x-inertia", "true")
        .follow_redirects()
        .await
        .assert_inertia()
        .component("vendor/meetings/Show")
        .equals("present.meeting.id", id.get())
        .etc();
    app.get(format!("/meetings/{id}/room"))
        .acting_as(&alan)
        .await
        .assert_not_found();
    Ok(())
}

// Who left the meeting's group sees the room without the chat; a huddle's chat is the conversation it runs in, which a
// member comes into as the page's button does, by starting it again.
#[laravel::test(app = web::create_app)]
async fn the_room_has_no_chat_for_who_left_it_and_a_huddle_has_its_conversation(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = crate::common::group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting.id;
    start_huddle(conversation, grace.member()).await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?;
    let group = meeting.conversation_id.unwrap();
    laravel_rust_chat::remove_member(group, grace.member(), grace.member()).await?;

    app.get(format!("/meetings/{huddle}/room"))
        .acting_as(&grace)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("chat.opened.conversation.id", conversation.get())
        .etc();
    app.get(format!("/meetings/{}/room", meeting.id))
        .acting_as(&grace)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("chat", Value::Null)
        .etc();
    Ok(())
}

// Who may use meetings but not write in their chat sees the room without it, rather than a chat that refuses them.
#[laravel::test(app = web::create_app)]
async fn the_room_has_no_chat_for_who_may_not_write_in_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let meeting = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?;
    db::table("users")
        .filter(col("id").eq(grace.id))
        .update(laravel::db::values! { abilities: "Use" })
        .await?;

    app.get(format!("/meetings/{}/room", meeting.id))
        .acting_as(&grace)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("chat", Value::Null)
        .etc();
    Ok(())
}

// A guest link opens the lobby, which asks to join at the address it came by; a changed one opens nothing.
#[laravel::test(app = web::create_app)]
async fn a_guest_link_opens_the_lobby(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let link = link(&app, &ada, id, None).await;

    app.get(&link)
        .await
        .assert_inertia()
        .component("vendor/meetings/Guest")
        .equals(
            "meeting",
            json!({ "title": "Office hour", "allows_recording": false, "can_transcribe": false }),
        )
        .equals("arrive_url", format!("http://localhost{link}"))
        .equals("closed", Value::Null)
        .equals("privacy_notice_url", "https://example.com/privacy")
        .etc();
    app.get(link.replacen("signature=", "signature=0", 1))
        .await
        .assert_forbidden();
    Ok(())
}

// A guest who comes by the link after the meeting ended sees the lobby say so rather than an error page, and still
// once the link ran out: a host couldn't hand out a new one. A link that ran out to a meeting still open says so and
// shows nothing of the meeting. As JSON the answers stay `409` and `410`.
#[laravel::test(app = web::create_app)]
async fn a_guest_link_after_the_end_or_its_time_says_so_in_the_lobby(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = laravel::queue::fake();
    let (ada, id) = open_to_guests().await?;
    let still_open = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Office hour")?).letting_guests_in(),
    )
    .await?
    .id;
    let link_to_ended = link(&app, &ada, id, Some(1)).await;
    let link_to_open = link(&app, &ada, still_open, Some(1)).await;
    end(id, &ada).await?;

    let lobby_says_ended = async |link: &str| {
        app.get(link)
            .await
            .assert_status(409)
            .assert_inertia()
            .component("vendor/meetings/Guest")
            .equals("closed", "ended")
            .etc();
        app.get(link)
            .header("accept", "application/json")
            .await
            .assert_status(409);
    };
    lobby_says_ended(&link_to_ended).await;
    app.get(&link_to_ended)
        .await
        .assert_inertia()
        .equals("meeting.title", "Office hour")
        .etc();

    app.travel(61.minutes());
    lobby_says_ended(&link_to_ended).await;
    app.get(&link_to_ended)
        .await
        .assert_inertia()
        .equals("meeting", Value::Null)
        .etc();
    app.get(&link_to_open)
        .await
        .assert_status(410)
        .assert_inertia()
        .component("vendor/meetings/Guest")
        .equals("closed", "expired")
        .equals("meeting", Value::Null)
        .etc();
    app.get(&link_to_open)
        .header("accept", "application/json")
        .await
        .assert_status(410);
    Ok(())
}

/// The fields `resources/js/vendor/meetings/answers.ts` declares for the answer type `name`.
fn declared(name: &str) -> Vec<String> {
    let file = include_str!("../../resources/js/vendor/meetings/answers.ts");
    let start = file
        .find(&format!("export type {name} = {{"))
        .unwrap_or_else(|| panic!("answers.ts declares no {name}"));
    let body = &file[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find("};").unwrap()];
    let mut fields: Vec<String> = body
        .split(';')
        .filter_map(|field| Some(field.split_once(':')?.0.trim().to_owned()))
        .collect();
    fields.sort();
    fields
}

/// The fields of the JSON object `answer`.
fn sent(answer: &Value) -> Vec<String> {
    let mut fields: Vec<String> = answer.as_object().unwrap().keys().cloned().collect();
    fields.sort();
    fields
}

// The answers the pages read without a page's props are declared by hand: they keep to what the routes send.
#[laravel::test(app = web::create_app)]
async fn the_answers_the_pages_read_are_declared_as_they_are_sent(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let (ada, id) = open_to_guests().await?;
    let grace = User::using("Grace").await?;
    let conversation = crate::common::group_of(&ada, &[&grace]).await?;
    let link = link(&app, &ada, id, None).await;
    let call = |method: &'static str, path: String, body: Option<Value>| {
        let app = &app;
        let ada = &ada;
        async move { crate::web::send(app, method, &path, Some(ada), body).await.json() }
    };

    let arrived = crate::guests::arrive(&app, &link, "Charles").await;
    let state_url = crate::guests::path_of(arrived["state_url"].as_str().unwrap());
    let standing = app.get(state_url).header("accept", "application/json").await.json();
    let answers = [
        (
            "MeetingJoined",
            call("POST", format!("/meetings/{id}/token"), None).await,
        ),
        (
            "MeetingStarted",
            call(
                "POST",
                "/meetings/huddles".into(),
                Some(json!({ "conversation": conversation.get() })),
            )
            .await,
        ),
        (
            "MeetingInvitedNow",
            call(
                "POST",
                format!("/meetings/{id}/participants"),
                Some(json!({ "members": [format!("p:{}", grace.id)] })),
            )
            .await,
        ),
        (
            "MeetingHungUp",
            call("POST", format!("/meetings/{id}/hang-up"), None).await,
        ),
        (
            "MeetingGuestLink",
            call("POST", format!("/meetings/{id}/guest-link"), Some(json!({}))).await,
        ),
        ("MeetingArrived", arrived),
        ("MeetingStanding", standing),
    ];

    for (name, answer) in answers {
        assert_eq!(sent(&answer), declared(name), "{name}: {answer}");
    }
    Ok(())
}

// The meeting page lists the recordings the reader may hear after the page, in three statements more than the page;
// who left before the recording started finds none.
#[laravel::test(app = web::create_app)]
async fn the_meeting_page_lists_what_the_reader_may_hear_after_the_page(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = laravel::queue::fake();
    let kept = Kept::new(&app).await?;
    let path = format!("/meetings/{}", kept.scene.id);

    let page = app.get(&path).acting_as(&kept.scene.ada).await.assert_inertia();
    page.component("vendor/meetings/Show")
        .deferred("default", &["recordings", "transcripts"])
        .missing("recordings")
        .missing("transcripts")
        .equals("can_transcribe", true)
        .etc();
    let statements = recording();
    page.load_deferred_props()
        .await
        .equals("recordings.0.id", kept.recording.get())
        .equals("recordings.0.state", "ready")
        .equals("recordings.0.can_manage", true)
        .equals(
            "recordings.0.recorded",
            json!([format!("p:{}", kept.scene.ada.id), format!("p:{}", kept.scene.grace.id)]),
        )
        .equals("transcripts", json!([]))
        .etc();
    let listing = taken(&statements);

    app.get(&path)
        .acting_as(&kept.scene.alan)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("recordings", json!([]))
        .etc();
    assert_eq!(
        listing,
        7 + 3 + 1,
        "the page's own, the recordings with their tracks and consents, and the transcripts"
    );
    Ok(())
}

// Who manages recordings sees those of every meeting with the meetings' titles and the names of who was recorded, in
// the same few statements however many there are; a host who may not finds the page refused.
#[laravel::test(app = web::create_app)]
async fn every_recording_is_listed_for_who_manages_them(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = laravel::queue::fake();
    let kept = Kept::new(&app).await?;
    let mara = User::may_do("Mara", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;

    let statements = recording();
    app.get("/meetings/recordings")
        .acting_as(&mara)
        .await
        .assert_inertia()
        .component("vendor/meetings/Recordings")
        .equals("recordings.0.id", kept.recording.get())
        .equals("recordings.0.can_manage", true)
        .equals(
            "meetings",
            json!([{ "id": kept.scene.id.get(), "title": "Review", "kind": "scheduled" }]),
        )
        .equals("people.0.name", "Ada")
        .equals("people.1.name", "Grace")
        .equals("more", false)
        .etc();
    assert_eq!(taken(&statements), 4, "recordings, tracks, consents, meetings");

    app.get(format!("/meetings/recordings?before={}", kept.recording.get()))
        .acting_as(&mara)
        .await
        .assert_inertia()
        .equals("recordings", json!([]))
        .etc();
    app.get("/meetings/recordings")
        .acting_as(&kept.scene.ada)
        .await
        .assert_forbidden();
    Ok(())
}
