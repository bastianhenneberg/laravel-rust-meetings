//! The meetings' tools for MCP clients: each asks for the holder's rights, then whether they take part in the meeting
//! it names and host it where it is for hosts, then for its arguments, and does what its route does.

use laravel::broadcast;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{ConversationId, Title};
use laravel_rust_meetings::{
    CallAnswer, GuestId, GuestName, LASTS_TOO_LONG, MAX_MEETING_HOURS, MAX_MONTHS_AHEAD, MEETING_ENDED, MeetingAbility,
    MeetingAccount, MeetingId, NOT_IN_THE_ROOM, NewMeeting, ONLY_HOSTS, ONLY_THE_PERSON, ONLY_WHO_STARTED_IT,
    RECORDING_NOT_ALLOWED, Records, STARTS_TOO_LATE, answer_call, arrive, call, end, join, schedule, start_recording,
    stop_recording,
};
use serde_json::{Value, json};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::guests::{arrive as guest_arrives, path_of};
use crate::web::mcp::{
    FORBIDDEN, NOT_FOUND, call_as_agent, create_app, create_app_that_records_conversations, done, invalid, note,
    reading_token, refused, rpc, token,
};
use crate::web::{User, asked_about, report};

/// What the tools name: a meeting Ada hosts with Grace, open to guests, with a guest waiting; a call of Grace that
/// rings for Ada; and a conversation of the two for a huddle.
struct Scene {
    meeting: MeetingId,
    guest: GuestId,
    call: MeetingId,
    conversation: ConversationId,
}

impl Scene {
    async fn of(ada: &User, grace: &User) -> laravel::Result<Self> {
        let meeting = schedule(
            ada.member(),
            NewMeeting::titled(Title::parse("Review")?)
                .with_members([grace.member()])
                .letting_guests_in()
                .allowing_recording(),
        )
        .await?;
        let guest = arrive(meeting.id, GuestName::parse("Charles").unwrap(), &[]).await?;
        let call = call(grace.member(), ada.member()).await?;
        Ok(Self {
            meeting: meeting.id,
            guest: guest.id,
            call: call.id,
            conversation: group_of(ada, &[grace]).await?,
        })
    }

    /// Each tool with arguments that do what it does, as Ada, in an order in which each still can.
    fn calls(&self, grace: &User, alan: &User) -> Vec<(&'static str, Value)> {
        let m = self.meeting.get();
        vec![
            ("meetings_list", json!({})),
            ("meeting_get", json!({ "meeting": m })),
            (
                "meeting_create",
                json!({ "title": "Planning", "members": [grace.member().to_string()] }),
            ),
            ("meeting_call", json!({ "member": grace.member().to_string() })),
            ("meeting_calls_list", json!({})),
            ("meeting_calls_seen", json!({})),
            ("meeting_settings_update", json!({ "ring_sound": false })),
            ("meeting_settings_get", json!({})),
            ("meeting_people", json!({ "name": "Gra" })),
            (
                "meeting_answer",
                json!({ "meeting": self.call.get(), "answer": "accept" }),
            ),
            ("meeting_message", json!({ "meeting": self.call.get(), "body": "Hi" })),
            (
                "meeting_invite",
                json!({ "meeting": m, "members": [alan.member().to_string()] }),
            ),
            (
                "meeting_remove",
                json!({ "meeting": m, "member": alan.member().to_string() }),
            ),
            ("meeting_join_token", json!({ "meeting": m })),
            ("meeting_guest_link", json!({ "meeting": m, "valid_for_hours": 2 })),
            ("meeting_guests_list", json!({ "meeting": m })),
            (
                "meeting_guest_admit",
                json!({ "meeting": m, "guest": self.guest.get() }),
            ),
            (
                "meeting_guest_turn_away",
                json!({ "meeting": m, "guest": self.guest.get() }),
            ),
            ("meeting_recording_allow", json!({ "meeting": m, "allowed": true })),
            ("meeting_recording_start", json!({ "meeting": m })),
            ("meeting_recording_stop", json!({ "meeting": m })),
            ("meeting_consent_give", json!({ "meeting": m, "kind": "recording" })),
            ("meeting_consent_withdraw", json!({ "meeting": m, "kind": "recording" })),
            ("meeting_transcripts_list", json!({})),
            ("meeting_transcripts_search", json!({ "query": "Morgen" })),
            ("meeting_transcript_read", json!({ "meeting": m, "transcript": 1 })),
            ("meeting_transcript_delete", json!({ "meeting": m, "transcript": 1 })),
            ("meeting_create", json!({ "conversation": self.conversation.get() })),
            ("meeting_hang_up", json!({ "meeting": m })),
            ("meeting_end", json!({ "meeting": m })),
        ]
    }
}

/// How many rows the meetings' tables hold, to see that a refused call changed nothing.
async fn rows() -> laravel::Result<Vec<u64>> {
    let mut rows = Vec::new();
    for table in [
        "meetings",
        "meeting_participants",
        "meeting_guests",
        "meeting_consents",
        "meeting_recordings",
    ] {
        rows.push(count(table).await?);
    }
    Ok(rows)
}

/// Waits out the limit of fifty calls a minute that MCP sets each holder, after every twentieth.
fn pace(app: &Application, calls: &mut u32) {
    *calls += 1;
    if calls.is_multiple_of(20) {
        app.travel(61.seconds());
    }
}

/// The arguments of a call with every value that isn't the key of the meeting made unreadable.
fn unreadable(arguments: &Value) -> Value {
    let mut arguments = arguments.clone();
    if let Some(fields) = arguments.as_object_mut() {
        for (name, value) in fields.iter_mut() {
            if name != "meeting" {
                *value = json!({ "not": "readable" });
            }
        }
        fields.insert("unknown".to_owned(), json!(true));
    }
    arguments
}

#[laravel::test(app = create_app)]
async fn every_tool_is_offered_and_a_reading_token_gets_only_those_that_read(app: Application) -> laravel::Result<()> {
    let ada = User::organizer("Ada").await?;
    let writing = token(&ada).await?;
    let reading = reading_token(&ada).await?;

    let all = rpc(&app, &writing, "tools/list", json!({})).await.json();
    let read = rpc(&app, &reading, "tools/list", json!({})).await.json();

    let names = |listed: &Value| -> Vec<String> {
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&all).len(), 31);
    assert_eq!(
        names(&read),
        [
            "meetings_list",
            "meeting_get",
            "meeting_calls_list",
            "meeting_settings_get",
            "meeting_people",
            "meeting_guests_list",
            "meeting_recordings_list",
            "meeting_transcripts_list",
            "meeting_transcripts_search",
            "meeting_transcript_read"
        ]
    );
    let create = all["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "meeting_create")
        .unwrap();
    let time = &create["inputSchema"]["properties"];
    assert_eq!(time["starts_at"]["description"], "at most 12 months from now");
    assert_eq!(
        time["ends_at"]["description"],
        "after starts_at, at most 24 hours after it"
    );
    let german: serde_json::Map<String, Value> = serde_json::from_str(include_str!("../../lang/de.json"))?;
    for tool in all["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], json!("object"), "{}", tool["name"]);
        assert_eq!(
            tool["inputSchema"]["additionalProperties"],
            json!(false),
            "{}",
            tool["name"]
        );
        assert!(
            german.contains_key(tool["description"].as_str().unwrap()),
            "{}",
            tool["name"]
        );
    }
    Ok(())
}

#[laravel::test(app = create_app)]
async fn without_a_token_nothing_is_called(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let before = rows().await?;

    for (tool, arguments) in scene.calls(&grace, &alan) {
        rpc(
            &app,
            "mtg_not-a-token",
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
        .await
        .assert_unauthorized();
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_may_not_use_meetings_is_refused_by_every_tool_before_its_arguments(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let nobody = User::may_do("Nobody", &[]).await?;
    let robot = User::organizer("Robot").await?;
    let before = rows().await?;
    let mut calls = 0;

    for user in [&nobody, &robot] {
        let token = token(user).await?;
        for (tool, arguments) in scene.calls(&grace, &alan) {
            assert_eq!(
                refused(&app, &token, tool, arguments.clone()).await,
                FORBIDDEN,
                "{tool}"
            );
            assert_eq!(
                refused(&app, &token, tool, unreadable(&arguments)).await,
                FORBIDDEN,
                "{tool}"
            );
            pace(&app, &mut calls);
        }
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

/// An agent at one of the application's MCP entrances, which comes without a token: not the meetings' own agents.
#[laravel::test(app = create_app)]
async fn an_entrances_agent_acts_only_as_far_as_its_person_and_its_access_may(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let nobody = User::may_do("Nobody", &[]).await?.id.to_string();
    let before = rows().await?;
    let mut calls = 0;

    for (tool, arguments) in scene.calls(&grace, &alan) {
        let answer = call_as_agent(&app, &nobody, tool, arguments).await;
        let refusal = match tool {
            "meeting_consent_give" | "meeting_join_token" | "meeting_guest_admit" => ONLY_THE_PERSON,
            _ => FORBIDDEN,
        };
        assert_eq!(
            answer["result"]["content"][0]["text"],
            json!(refusal),
            "{tool}: {answer}"
        );
        pace(&app, &mut calls);
    }
    let planning = json!({ "title": "Planned by an agent", "members": [grace.member().to_string()] });
    let reading = call_as_agent(&app, &format!("{};read", ada.id), "meeting_create", planning.clone()).await;
    assert_eq!(
        reading["error"]["message"],
        json!("Unknown tool: meeting_create"),
        "{reading}"
    );
    assert_eq!(rows().await?, before);

    let created = call_as_agent(&app, &ada.id.to_string(), "meeting_create", planning).await;
    assert_eq!(created["result"]["isError"], json!(false), "{created}");
    let planned: Option<i64> = laravel::db::table("meetings")
        .filter(laravel::db::col("title").eq("Planned by an agent"))
        .value("id")
        .await?;
    let planned = MeetingId::new(planned.expect("the meeting was scheduled"));
    assert_eq!(
        participant_column::<String>(planned, ada.member(), "role").await?,
        Some("host".to_owned())
    );

    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_entrances_agent_neither_consents_nor_joins_for_its_person_but_withdraws_and_answers(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let m = scene.meeting.get();
    let before = rows().await?;

    for (tool, arguments) in [
        ("meeting_consent_give", json!({ "meeting": m, "kind": "recording" })),
        ("meeting_join_token", json!({ "meeting": m })),
    ] {
        let answer = call_as_agent(&app, &grace.id.to_string(), tool, arguments.clone()).await;
        assert_eq!(answer["result"]["isError"], json!(true), "{tool}: {answer}");
        assert_eq!(
            answer["result"]["content"][0]["text"],
            json!(ONLY_THE_PERSON),
            "{tool}: {answer}"
        );
        done(&app, &token(&grace).await?, tool, arguments).await;
    }
    assert_eq!(count("meeting_consents").await?, before[3] + 1);
    let logged: Vec<(String, String)> = laravel::db::table("mcp_actions")
        .filter(laravel::db::col("agent_principal").eq("assistant"))
        .order_by("id")
        .select(["tool", "outcome"])
        .get()
        .await?;
    assert_eq!(
        logged,
        [
            ("meeting_consent_give".to_owned(), "denied".to_owned()),
            ("meeting_join_token".to_owned(), "denied".to_owned()),
        ]
    );

    let withdrawn = call_as_agent(
        &app,
        &grace.id.to_string(),
        "meeting_consent_withdraw",
        json!({ "meeting": m, "kind": "recording" }),
    )
    .await;
    assert_eq!(withdrawn["result"]["isError"], json!(false), "{withdrawn}");
    let withdrawn_at: Option<Option<Timestamp>> = laravel::db::table("meeting_consents")
        .filter(laravel::db::col("meeting_id").eq(scene.meeting))
        .value("withdrawn_at")
        .await?;
    assert!(withdrawn_at.flatten().is_some());

    let answered = call_as_agent(
        &app,
        &ada.id.to_string(),
        "meeting_answer",
        json!({ "meeting": scene.call.get(), "answer": "accept" }),
    )
    .await;
    assert_eq!(answered["result"]["isError"], json!(false), "{answered}");
    assert_eq!(
        participant_column::<String>(scene.call, ada.member(), "call_state").await?,
        Some("accepted".to_owned())
    );

    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_entrances_agent_does_not_let_itself_in_as_a_guest_but_turns_guests_away(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let m = Scene::of(&ada, &grace).await?.meeting;
    let agent = ada.id.to_string();

    let handed_out = call_as_agent(&app, &agent, "meeting_guest_link", json!({ "meeting": m })).await;
    let link = path_of(handed_out["result"]["structuredContent"]["url"].as_str().unwrap());
    let arrived = guest_arrives(&app, &link, "Ada").await;
    let guest = json!({ "meeting": m, "guest": arrived["guest"]["id"] });
    let admitted = call_as_agent(&app, &agent, "meeting_guest_admit", guest.clone()).await;

    assert_eq!(admitted["result"]["content"][0]["text"], json!(ONLY_THE_PERSON));
    let logged: Option<String> = laravel::db::table("mcp_actions")
        .filter(laravel::db::col("agent_principal").eq("assistant"))
        .filter(laravel::db::col("tool").eq("meeting_guest_admit"))
        .value("outcome")
        .await?;
    assert_eq!(logged.as_deref(), Some("denied"));
    let token = path_of(arrived["token_url"].as_str().unwrap());
    app.post(&token).await.assert_status(409);
    done(&app, &self::token(&ada).await?, "meeting_guest_admit", guest).await;
    app.post(&token).await.assert_ok();

    let unwanted = guest_arrives(&app, &link, "Mallory").await;
    let turned_away = json!({ "meeting": m, "guest": unwanted["guest"]["id"] });
    let answer = call_as_agent(&app, &agent, "meeting_guest_turn_away", turned_away).await;
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    app.get(path_of(unwanted["state_url"].as_str().unwrap()))
        .await
        .assert_json_path("state", "turned_away");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn scheduling_guest_links_recording_and_the_chat_need_their_own_right(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let scene = Scene::of(&ada, &grace).await?;
    db_abilities(&ada, "Use").await?;
    let token = token(&ada).await?;
    let before = rows().await?;

    let scheduling = refused(&app, &token, "meeting_create", json!({ "title": 7 })).await;
    let linking = refused(
        &app,
        &token,
        "meeting_guest_link",
        json!({ "meeting": scene.meeting.get(), "valid_for_hours": "x" }),
    )
    .await;
    let writing = refused(
        &app,
        &token,
        "meeting_message",
        json!({ "meeting": scene.meeting.get(), "body": 7 }),
    )
    .await;

    let arguments = json!({ "meeting": scene.meeting.get(), "unknown": 7 });
    let recording = refused(&app, &token, "meeting_recording_start", arguments).await;
    let unreadable = json!({ "meeting": scene.meeting.get(), "allowed": "x" });
    let allowing = refused(&app, &token, "meeting_recording_allow", unreadable).await;
    for refusal in [scheduling, linking, writing, recording, allowing] {
        assert_eq!(refusal, FORBIDDEN);
    }
    assert_eq!(rows().await?, before);
    // Whoever hosts may stop a recording.
    let stopping = json!({ "meeting": scene.meeting.get() });
    done(&app, &token, "meeting_recording_stop", stopping).await;
    done(
        &app,
        &token,
        "meeting_create",
        json!({ "conversation": scene.conversation.get() }),
    )
    .await;
    Ok(())
}

async fn db_abilities(user: &User, abilities: &str) -> laravel::Result<()> {
    laravel::db::table("users")
        .filter(laravel::db::col("id").eq(user.id))
        .update(laravel::db::values! { abilities: abilities })
        .await?;
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_doesnt_take_part_finds_nothing_before_their_arguments_are_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::recorder("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let token = token(&alan).await?;
    let before = rows().await?;
    let mut calls = 0;

    for (tool, arguments) in scene.calls(&grace, &alan) {
        if arguments.get("meeting").is_none() {
            continue;
        }
        assert_eq!(
            refused(&app, &token, tool, arguments.clone()).await,
            NOT_FOUND,
            "{tool}"
        );
        assert_eq!(
            refused(&app, &token, tool, unreadable(&arguments)).await,
            NOT_FOUND,
            "{tool}"
        );
        pace(&app, &mut calls);
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_participant_who_doesnt_host_is_refused_the_hosts_tools_before_their_arguments(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let alan = User::using("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let token = token(&grace).await?;
    let before = rows().await?;
    let hosts_only = [
        "meeting_invite",
        "meeting_guest_link",
        "meeting_guests_list",
        "meeting_guest_admit",
        "meeting_guest_turn_away",
        "meeting_end",
        "meeting_recording_allow",
        "meeting_recording_start",
        "meeting_recording_stop",
        "meeting_transcript_delete",
    ];

    for (tool, arguments) in scene.calls(&grace, &alan) {
        if hosts_only.contains(&tool) {
            assert_eq!(
                refused(&app, &token, tool, unreadable(&arguments)).await,
                ONLY_HOSTS,
                "{tool}"
            );
        }
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn invalid_arguments_are_refused_by_field(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let barred = User::may_do("Barred", &[]).await?;
    let scene = Scene::of(&ada, &grace).await?;
    let token = token(&ada).await?;
    let m = scene.meeting.get();
    let before = rows().await?;

    for (tool, arguments, field) in [
        ("meetings_list", json!({ "shelf": "yesterday" }), "shelf"),
        ("meeting_create", json!({ "title": "" }), "title"),
        (
            "meeting_create",
            json!({ "title": "Review", "context_kind": "project" }),
            "context_id",
        ),
        ("meeting_create", json!({ "conversation": "first" }), "conversation"),
        ("meeting_call", json!({ "member": "x:1" }), "member"),
        ("meeting_people", json!({ "name": " " }), "name"),
        ("meeting_people", json!({ "name": "a".repeat(101) }), "name"),
        ("meeting_people", json!({ "name": "Ada\u{202E}" }), "name"),
        (
            "meeting_call",
            json!({ "member": barred.member().to_string() }),
            "member",
        ),
        (
            "meeting_answer",
            json!({ "meeting": scene.call.get(), "answer": "maybe" }),
            "answer",
        ),
        ("meeting_invite", json!({ "meeting": m, "members": ["x:1"] }), "members"),
        ("meeting_message", json!({ "meeting": m, "body": "" }), "body"),
        ("meeting_remove", json!({ "meeting": m, "member": "nobody" }), "member"),
        (
            "meeting_guest_link",
            json!({ "meeting": m, "valid_for_hours": 0 }),
            "valid_for_hours",
        ),
        (
            "meeting_guest_admit",
            json!({ "meeting": m, "guest": "first" }),
            "guest",
        ),
        (
            "meeting_consent_give",
            json!({ "meeting": m, "kind": "photos" }),
            "kind",
        ),
        ("meeting_get", json!({ "meeting": "first" }), "meeting"),
        ("meeting_join_token", json!({ "meeting": "first" }), "meeting"),
        ("meeting_guests_list", json!({ "meeting": "first" }), "meeting"),
        (
            "meeting_guest_turn_away",
            json!({ "meeting": m, "guest": "first" }),
            "guest",
        ),
        (
            "meeting_consent_withdraw",
            json!({ "meeting": m, "kind": "photos" }),
            "kind",
        ),
        ("meeting_end", json!({}), "meeting"),
    ] {
        let errors = invalid(&app, &token, tool, arguments).await;
        assert!(errors[field][0].is_string(), "{tool}: {errors}");
    }

    assert_eq!(rows().await?, before);
    Ok(())
}

// The tool keeps to the limits the page does: a start at most twelve months ahead, an end at most a day after it.
#[laravel::test(app = create_app)]
async fn a_meeting_created_by_a_tool_keeps_to_the_limits_of_its_time(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let token = token(&ada).await?;
    app.freeze_second();
    let latest = laravel::now().timestamp().plus(MAX_MONTHS_AHEAD.months());
    let in_2207: Timestamp = "2207-01-01T00:00:00Z".parse()?;
    let at = |starts_at: Timestamp, ends_at: Timestamp| json!({ "title": "Review", "starts_at": starts_at.to_string(), "ends_at": ends_at.to_string() });

    let too_late = invalid(&app, &token, "meeting_create", at(in_2207, in_2207 + 1.hours())).await;
    let too_long = invalid(&app, &token, "meeting_create", at(latest, in_2207)).await;
    assert_eq!(too_late["starts_at"][0], STARTS_TOO_LATE);
    assert_eq!(too_long["ends_at"][0], LASTS_TOO_LONG);
    assert_eq!(count("meetings").await?, 0);

    let longest = done(
        &app,
        &token,
        "meeting_create",
        at(latest, latest + MAX_MEETING_HOURS.hours()),
    )
    .await;
    assert_eq!(longest["kind"], "scheduled");
    assert_eq!(count("meetings").await?, 1);
    Ok(())
}

/// A field `tool` doesn't have is refused by its name, and what the call did until then is undone.
async fn refuses_a_misspelled_field(app: &Application, token: &str, tool: &str, arguments: &Value) {
    let mut misspelled = arguments.clone();
    misspelled["meting"] = json!(1);
    assert_eq!(
        invalid(app, token, tool, misspelled).await,
        json!({ "meting": ["The tool has no such field."] }),
        "{tool}"
    );
}

#[laravel::test(app = create_app)]
async fn every_tool_does_what_its_route_does(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let token = token(&ada).await?;
    let mut answers = Vec::new();
    let mut calls = 0;

    for (tool, arguments) in scene.calls(&grace, &alan) {
        // A meeting that was never recorded has no transcript to read or delete: they have a test of their own.
        if tool.starts_with("meeting_transcript_") {
            continue;
        }
        refuses_a_misspelled_field(&app, &token, tool, &arguments).await;
        pace(&app, &mut calls);
        answers.push((tool, done(&app, &token, tool, arguments).await));
        pace(&app, &mut calls);
    }

    let answer = |name: &str| answers.iter().rev().find(|(tool, _)| *tool == name).unwrap().1.clone();
    assert_eq!(answer("meetings_list")["meetings"].as_array().unwrap().len(), 2);
    assert_eq!(answer("meeting_get")["role"], "host");
    assert_eq!(answer("meeting_settings_get"), json!({ "ring_sound": false }));
    assert_eq!(
        answer("meeting_people"),
        json!({ "people": [{ "key": grace.member().to_string(), "name": "Grace" }] })
    );
    assert_eq!(answer("meeting_join_token")["url"], "wss://media.test");
    assert!(
        answer("meeting_guest_link")["url"]
            .as_str()
            .unwrap()
            .contains("signature=")
    );
    assert_eq!(answer("meeting_guests_list")["guests"][0]["state"], "waiting");
    assert_eq!(answer("meeting_recording_start")["state"], "running");
    let recordings: Vec<String> = laravel::db::table("meeting_recordings").pluck("state").await?;
    assert_eq!(recordings, ["ended"]);
    assert_eq!(answer("meeting_create")["is_new"], true);
    assert_eq!(answer("meeting_hang_up"), json!({ "ended": false }));
    assert_eq!(answer("meeting_invite")["invited"][0]["id"], alan.id);
    assert_eq!(
        answer("meeting_message")["conversation_id"],
        meeting_column::<i64>(scene.call, "conversation_id").await?.unwrap()
    );
    assert_eq!(count("meetings").await?, 5);
    assert_eq!(
        participant_column::<String>(scene.call, ada.member(), "call_state").await?,
        Some("accepted".to_owned())
    );
    assert_eq!(
        participant_column::<String>(scene.meeting, alan.member(), "role").await?,
        None
    );
    assert_eq!(count("meeting_consents").await?, 1);
    let withdrawn: Option<Timestamp> = laravel::db::table("meeting_consents")
        .filter(laravel::db::col("meeting_id").eq(scene.meeting))
        .filter(laravel::db::col("kind").eq("recording"))
        .value("withdrawn_at")
        .await?;
    assert!(withdrawn.is_some());
    let guest = |column: &'static str| {
        laravel::db::table("meeting_guests")
            .filter(laravel::db::col("id").eq(scene.guest))
            .value::<Timestamp>(column)
    };
    assert!(guest("admitted_at").await?.is_some());
    assert!(guest("turned_away_at").await?.is_some());
    let kinds: Vec<String> = laravel::db::table("meetings").order_by("id").pluck("kind").await?;
    assert_eq!(kinds, ["scheduled", "call", "scheduled", "call", "instant"]);
    let planning: Option<i64> = laravel::db::table("meetings")
        .filter(laravel::db::col("title").eq("Planning"))
        .value("id")
        .await?;
    let planning = MeetingId::new(planning.unwrap());
    assert_eq!(
        participant_column::<String>(planning, grace.member(), "role").await?,
        Some("member".to_owned())
    );
    let called: Option<i64> = laravel::db::table("meetings")
        .filter(laravel::db::col("kind").eq("call"))
        .filter(laravel::db::col("created_by_id").eq(ada.id))
        .value("id")
        .await?;
    assert_eq!(
        participant_column::<String>(MeetingId::new(called.unwrap()), grace.member(), "call_state").await?,
        Some("ringing".to_owned())
    );
    assert!(
        meeting_column::<Timestamp>(scene.meeting, "started_at")
            .await?
            .is_some()
    );
    assert!(meeting_column::<Timestamp>(scene.meeting, "ended_at").await?.is_some());
    queue.assert_pushed_times::<laravel_rust_meetings::TellMediaServer>(3);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn the_holder_lists_their_own_calls_and_sees_what_they_missed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let missed = call(ada.member(), grace.member()).await?;
    laravel_rust_meetings::end(missed.id, &ada).await?;
    let token = token(&grace).await?;

    let listed = done(&app, &token, "meeting_calls_list", json!({})).await;
    done(&app, &token, "meeting_calls_seen", json!({})).await;

    assert_eq!(listed["calls"].as_array().unwrap().len(), 1);
    assert_eq!(listed["calls"][0]["meeting_id"], missed.id.get());
    assert_eq!(listed["calls"][0]["direction"], "incoming");
    assert_eq!(listed["calls"][0]["outcome"], "missed");
    assert_eq!(listed["calls"][0]["is_unseen"], true);
    assert_eq!(laravel_rust_meetings::unseen_missed_calls(grace.member()).await?, 0);
    let older = done(&app, &token, "meeting_calls_list", json!({ "before": missed.id.get() })).await;
    assert_eq!(older, json!({ "calls": [] }));
    let invalid = invalid(&app, &token, "meeting_calls_list", json!({ "before": "yesterday" })).await;
    assert!(invalid["before"].is_array(), "{invalid}");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn an_agent_is_called_and_joins_as_itself(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let assistant = User::may_do("Assistant", &[MeetingAbility::Use]).await?;
    let called = call(ada.member(), assistant.member()).await?;
    let token = token(&assistant).await?;

    let joined = done(
        &app,
        &token,
        "meeting_join_token",
        json!({ "meeting": called.id.get() }),
    )
    .await;

    assert_eq!(joined["attendee"], "a:1");
    assert_eq!(
        participant_column::<String>(called.id, assistant.member(), "call_state").await?,
        Some("accepted".to_owned())
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn the_room_opens_once_the_tools_transaction_let_go_of_the_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let meeting = schedule(ada.member(), NewMeeting::titled(Title::parse("Review")?)).await?;
    let room = room_of(meeting.id).await?;
    let marker = room.clone();
    laravel::db::listen(move |query| {
        let sql = query.sql.to_lowercase();
        if sql.starts_with("commit") || sql.starts_with("release") {
            note(format!("{sql} {marker}"));
        }
    });

    done(
        &app,
        &token(&ada).await?,
        "meeting_join_token",
        json!({ "meeting": meeting.id.get() }),
    )
    .await;

    let asked = asked_about(&room);
    let position = |what: &str| asked.iter().position(|line| line.starts_with(what));
    let (token_at, opened_at) = (position("token"), position("open"));
    assert!(token_at.is_some() && token_at < opened_at, "{asked:?}");
    assert!(
        asked[token_at.unwrap()..opened_at.unwrap()]
            .iter()
            .any(|line| line.starts_with("release") || line.starts_with("commit")),
        "{asked:?}"
    );
    assert!(meeting_column::<Timestamp>(meeting.id, "started_at").await?.is_some());
    Ok(())
}

#[laravel::test(app = create_app)]
async fn the_list_tool_shows_the_huddles_that_run_in_the_holders_conversations(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let conversation = group_of(&ada, &[&grace]).await?;
    let huddle = laravel_rust_meetings::start_huddle(conversation, ada.member())
        .await?
        .meeting
        .id;
    let token = token(&grace).await?;

    let running = done(&app, &token, "meetings_list", json!({ "shelf": "running" })).await;
    let open = done(&app, &token, "meetings_list", json!({})).await;

    assert_eq!(running["meetings"][0]["id"], huddle.get());
    assert_eq!(running["meetings"].as_array().map(Vec::len), Some(1));
    assert_eq!(open["meetings"].as_array().map(Vec::len), Some(0));
    Ok(())
}

#[laravel::test(app = create_app)]
async fn scheduling_a_meeting_to_record_takes_the_right_and_an_agent_consents_for_itself_only_there(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let assistant = User::using("Assistant").await?;
    let wanted = json!({ "title": "Review", "members": ["a:1"], "allows_recording": true });

    let without = refused(&app, &token(&grace).await?, "meeting_create", wanted.clone()).await;
    let created = done(&app, &token(&ada).await?, "meeting_create", wanted).await;
    let meeting = json!({ "meeting": created["id"] });
    let answer = json!({ "meeting": created["id"], "kind": "recording" });
    let own = token(&assistant).await?;
    let asked = done(&app, &own, "meeting_get", meeting.clone()).await;
    done(&app, &own, "meeting_consent_withdraw", answer.clone()).await;
    let declined = done(&app, &own, "meeting_get", meeting.clone()).await;
    done(&app, &own, "meeting_consent_give", answer).await;
    let given = done(&app, &own, "meeting_get", meeting).await;
    let plain = json!({ "title": "Plain", "members": ["a:1"] });
    let plain = done(&app, &token(&grace).await?, "meeting_create", plain).await;
    let plain_answer = json!({ "meeting": plain["id"], "kind": "transcript" });
    let not_kept = refused(&app, &own, "meeting_consent_give", plain_answer.clone()).await;
    done(&app, &own, "meeting_consent_withdraw", plain_answer).await;

    assert_eq!(without, FORBIDDEN);
    assert_eq!(created["allows_recording"], true);
    assert_eq!(asked["recording_answer"], Value::Null);
    assert_eq!(declined["recording_answer"], "declined");
    assert_eq!(given["recording_answer"], "given");
    assert!(not_kept.contains(RECORDING_NOT_ALLOWED), "{not_kept}");
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_tool_turns_the_holder_away_in_their_language(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let hilde = User::using("Hilde").await?;
    let grace = User::using("Grace").await?;
    let plain = json!({ "title": "Plain", "members": [format!("p:{}", hilde.id), format!("p:{}", grace.id)] });
    let plain = done(&app, &token(&ada).await?, "meeting_create", plain).await;
    let meeting = json!({ "meeting": plain["id"] });
    let consent = json!({ "meeting": plain["id"], "kind": "recording" });
    let german = token(&hilde).await?;
    let english = token(&grace).await?;

    let not_kept = refused(&app, &german, "meeting_consent_give", consent.clone()).await;
    let not_hers = refused(&app, &german, "meeting_end", meeting.clone()).await;
    let not_kept_in_english = refused(&app, &english, "meeting_consent_give", consent).await;
    let not_hers_in_english = refused(&app, &english, "meeting_end", meeting).await;

    assert_eq!(not_kept, "Dieses Meeting wurde ohne Aufnahme geplant.");
    assert_eq!(not_hers, "Das kann nur die Leitung dieses Meetings.");
    assert_eq!(not_kept_in_english, RECORDING_NOT_ALLOWED);
    assert_eq!(not_hers_in_english, ONLY_HOSTS);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn recordings_are_listed_and_deleted_and_a_consent_withdrawn_on_request_by_tool(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let kept = crate::kept::Kept::new(&app).await?;
    let (ada, grace, alan) = (&kept.scene.ada, &kept.scene.grace, &kept.scene.alan);
    let (m, r) = (kept.scene.id.get(), kept.recording.get());
    let manager = User::may_do("Mia", &[MeetingAbility::Use, MeetingAbility::ManageRecordings]).await?;
    let stranger = User::recorder("Sam").await?;
    let (host, member, outsider) = (token(ada).await?, token(grace).await?, token(&stranger).await?);
    let delete = json!({ "meeting": m, "recording": r });
    let on_request = json!({ "meeting": m, "kind": "recording", "attendee": grace.member().to_string() });

    let heard = done(&app, &member, "meeting_recordings_list", json!({ "meeting": m })).await;
    assert_eq!(heard["recordings"][0]["can_manage"], false);
    let none = done(
        &app,
        &token(alan).await?,
        "meeting_recordings_list",
        json!({ "meeting": m }),
    )
    .await;
    assert_eq!(none["recordings"], json!([]));
    assert_eq!(
        refused(&app, &host, "meeting_recordings_list", json!({})).await,
        FORBIDDEN
    );
    let all = done(&app, &token(&manager).await?, "meeting_recordings_list", json!({})).await;
    assert_eq!(all["recordings"][0]["id"], r);

    // The right and the recording come before the arguments: who has no part learns nothing, who doesn't host is
    // refused, whatever they send.
    for (tool, arguments) in [
        ("meeting_recording_delete", &delete),
        ("meeting_consent_withdraw", &on_request),
    ] {
        let mut unreadable = arguments.clone();
        unreadable["recording"] = json!({ "not": "readable" });
        unreadable["attendee"] = json!({ "not": "readable" });
        unreadable["kind"] = json!({ "not": "readable" });
        assert_eq!(
            refused(&app, &outsider, tool, unreadable.clone()).await,
            NOT_FOUND,
            "{tool}"
        );
        assert_eq!(refused(&app, &member, tool, unreadable).await, ONLY_HOSTS, "{tool}");
    }
    assert!(
        invalid(
            &app,
            &host,
            "meeting_recording_delete",
            json!({ "meeting": m, "recording": "first" })
        )
        .await["recording"]
            .is_array()
    );
    let wrong = json!({ "meeting": m, "kind": "recording", "attendee": "x:1" });
    assert_eq!(
        invalid(&app, &host, "meeting_consent_withdraw", wrong).await["attendee"],
        json!(["Choose a person, an agent or a guest."])
    );
    assert_eq!(count("meeting_recordings").await?, 1);

    done(&app, &host, "meeting_consent_withdraw", on_request).await;
    let withdrawn: Option<Timestamp> = laravel::db::table("meeting_consents")
        .filter(laravel::db::col("attendee_id").eq(grace.id))
        .value("withdrawn_at")
        .await?;
    assert!(withdrawn.is_some());
    done(&app, &host, "meeting_recording_delete", delete).await;
    assert_eq!(count("meeting_recordings").await?, 0);
    assert_eq!(kept.kept_files().await?, Vec::<String>::new());
    Ok(())
}

// As on the page, a search by tool is kept in the log for each transcript it read lines of, and one that read none not.
#[laravel::test(app = create_app)]
async fn a_search_by_tool_keeps_in_the_log_each_transcript_it_read_from(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
    use crate::web::Heard;
    use laravel_rust_meetings::TranscriptAccessed;

    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let events = laravel::event::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let (member, invited) = (token(&written.scene.grace).await?, token(&written.lin).await?);
    let morgen = json!({ "query": "Morgen" });

    done(&app, &invited, "meeting_transcripts_search", morgen.clone()).await;
    events.assert_not_dispatched::<TranscriptAccessed>();
    let found = done(&app, &member, "meeting_transcripts_search", morgen).await;

    if crate::common::searches_what_the_test_wrote() {
        assert_eq!(found["hits"][0]["text"], "Guten Morgen");
        events.assert_dispatched_times::<TranscriptAccessed>(1);
        events.assert_dispatched_where::<TranscriptAccessed>(|accessed| {
            accessed.transcript_id == written.transcript
                && accessed.by == written.scene.grace.member()
                && !accessed.downloaded
        });
    } else {
        events.assert_not_dispatched::<TranscriptAccessed>();
    }
    Ok(())
}

#[laravel::test(app = create_app)]
async fn transcripts_are_searched_read_and_deleted_by_tool(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
    use crate::web::Heard;

    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let (ada, grace) = (&written.scene.ada, &written.scene.grace);
    let (m, t) = (written.scene.id.get(), written.transcript.get());
    let stranger = User::recorder("Sam").await?;
    let (host, member, outsider, invited) = (
        token(ada).await?,
        token(grace).await?,
        token(&stranger).await?,
        token(&written.lin).await?,
    );
    let key = json!({ "meeting": m, "transcript": t });

    let found = done(
        &app,
        &member,
        "meeting_transcripts_search",
        json!({ "query": "Morgen" }),
    )
    .await;
    if crate::common::searches_what_the_test_wrote() {
        assert_eq!(found["hits"][0]["speaker"], "Grace");
        assert_eq!(found["hits"][0]["kind"], "scheduled");
        assert!(found["hits"][0]["recorded_at"].is_string());
        assert_eq!(found["hits"][0]["text"], "Guten Morgen");
    }
    let nothing = done(
        &app,
        &invited,
        "meeting_transcripts_search",
        json!({ "query": "Morgen" }),
    )
    .await;
    assert_eq!(nothing["hits"], json!([]));
    assert_eq!(
        invalid(
            &app,
            &member,
            "meeting_transcripts_search",
            json!({ "query": "a".repeat(201) })
        )
        .await["query"],
        json!(["Search for at most 200 characters."])
    );

    let read = done(&app, &member, "meeting_transcript_read", key.clone()).await;
    assert_eq!(read["total"], 3);
    assert_eq!(
        read["lines"][1],
        json!({ "at": "00:00:12", "speaker": "Grace", "text": "Guten Morgen" })
    );
    let listed = done(&app, &member, "meeting_transcript_read", json!({ "meeting": m })).await;
    assert_eq!(listed["transcripts"], json!([t]));
    assert_eq!(listed["transcript"]["id"], t);
    let searched = done(
        &app,
        &member,
        "meeting_transcript_read",
        json!({ "meeting": m, "transcript": t, "query": "fangen", "from_line": 0, "limit": 10 }),
    )
    .await;
    if crate::common::searches_what_the_test_wrote() {
        assert_eq!(searched["lines"].as_array().map(Vec::len), Some(1));
    }
    assert_eq!(
        refused(&app, &invited, "meeting_transcript_read", key.clone()).await,
        NOT_FOUND
    );

    // The right and the transcript come before the arguments: who has no part learns nothing, who doesn't host is
    // refused, whatever they send.
    let mut unreadable = key.clone();
    unreadable["transcript"] = json!({ "not": "readable" });
    for tool in ["meeting_transcript_read", "meeting_transcript_delete"] {
        assert_eq!(
            refused(&app, &outsider, tool, unreadable.clone()).await,
            NOT_FOUND,
            "{tool}"
        );
    }
    assert_eq!(
        refused(&app, &member, "meeting_transcript_delete", unreadable).await,
        ONLY_HOSTS
    );
    assert!(
        invalid(
            &app,
            &host,
            "meeting_transcript_delete",
            json!({ "meeting": m, "transcript": "first" })
        )
        .await["transcript"]
            .is_array()
    );
    assert_eq!(count("meeting_transcripts").await?, 1);

    done(&app, &host, "meeting_transcript_delete", key).await;
    assert_eq!(count("meeting_transcripts").await?, 0);
    assert_eq!(count("meeting_transcript_lines").await?, 0);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn who_is_removed_from_the_meeting_finds_no_transcript_of_it_by_tool(app: Application) -> laravel::Result<()> {
    use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
    use crate::web::Heard;

    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = Written::new(&app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(&app).await.assert_succeeded();
    let grace = token(&written.scene.grace).await?;
    let key = json!({ "meeting": written.scene.id.get(), "transcript": written.transcript.get() });
    let search = json!({ "query": "Morgen" });
    done(&app, &grace, "meeting_transcript_read", key.clone()).await;
    if crate::common::searches_what_the_test_wrote() {
        let found = done(&app, &grace, "meeting_transcripts_search", search.clone()).await;
        assert_eq!(found["hits"].as_array().map(Vec::len), Some(1));
    }

    laravel_rust_meetings::remove(written.scene.id, &written.scene.ada, written.scene.grace.member()).await?;

    let found = done(&app, &grace, "meeting_transcripts_search", search).await;
    assert_eq!(found["hits"], json!([]));
    assert_eq!(refused(&app, &grace, "meeting_transcript_read", key).await, NOT_FOUND);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_tool_turned_away_for_the_meetings_state_tells_why_and_is_logged_as_denied(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let scene = Scene::of(&ada, &grace).await?;
    let token = token(&ada).await?;
    let meeting = json!({ "meeting": scene.meeting.get() });
    done(&app, &token, "meeting_end", meeting.clone()).await;

    let said = refused(&app, &token, "meeting_join_token", meeting).await;

    assert_eq!(said, MEETING_ENDED);
    let outcome: Option<String> = laravel::db::table("mcp_actions")
        .filter(laravel::db::col("tool").eq("meeting_join_token"))
        .value("outcome")
        .await?;
    assert_eq!(outcome.as_deref(), Some("denied"));
    Ok(())
}

/// A call of Ada, which Grace accepted; each of `present` is in its room.
async fn accepted_call(app: &Application, ada: &User, grace: &User, present: &[&User]) -> laravel::Result<MeetingId> {
    let called = call(ada.member(), grace.member()).await?.id;
    answer_call(called, grace.member(), CallAnswer::Accept).await?;
    let room = room_of(called).await?;
    for user in present {
        join(called, *user).await?;
        report(app, &format!("joined {room} {}", user.member()))
            .await
            .assert_no_content();
    }
    Ok(called)
}

#[laravel::test(app = create_app_that_records_conversations)]
async fn recording_a_call_by_a_tool_asks_for_the_right_and_the_room_before_its_arguments(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let stranger = User::recorder("Alan").await?;
    let called = accepted_call(&app, &ada, &grace, &[&ada]).await?;
    let (adas, graces, strangers) = (token(&ada).await?, token(&grace).await?, token(&stranger).await?);
    let start = "meeting_recording_start";
    let unread = json!({ "meeting": called.get(), "records": { "not": "readable" } });

    assert_eq!(refused(&app, &adas, start, unread.clone()).await, FORBIDDEN);
    assert_eq!(refused(&app, &strangers, start, unread.clone()).await, NOT_FOUND);
    let errors = invalid(&app, &graces, start, unread).await;
    assert!(errors["records"][0].is_string(), "{errors}");
    let sound = json!({ "meeting": called.get(), "records": "sound" });
    assert_eq!(refused(&app, &graces, start, sound.clone()).await, NOT_IN_THE_ROOM);
    assert_eq!(count("meeting_recordings").await?, 0);

    let room = room_of(called).await?;
    report(&app, &format!("joined {room} {}", grace.member()))
        .await
        .assert_no_content();
    assert_eq!(done(&app, &graces, start, sound).await["state"], "running");
    let stop = json!({ "meeting": called.get() });
    assert_eq!(
        refused(&app, &strangers, "meeting_recording_stop", stop.clone()).await,
        NOT_FOUND
    );
    done(&app, &graces, "meeting_recording_stop", stop).await;
    let states: Vec<String> = laravel::db::table("meeting_recordings").pluck("state").await?;
    assert_eq!(states, ["ended"]);
    Ok(())
}

/// An agent with an account of its own that may record is called and takes part, but never comes into a room.
#[laravel::test(app = create_app_that_records_conversations)]
async fn an_agent_records_no_call_it_isnt_in(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let assistant = User::recorder("Assistant").await?;
    let called = accepted_call(&app, &ada, &assistant, &[&ada]).await?;

    let answer = refused(
        &app,
        &token(&assistant).await?,
        "meeting_recording_start",
        json!({ "meeting": called.get() }),
    )
    .await;

    assert_eq!(answer, NOT_IN_THE_ROOM);
    assert_eq!(count("meeting_recordings").await?, 0);
    Ok(())
}

/// Grace recorded the call Ada made: who only called is refused before their arguments are read.
#[laravel::test(app = create_app_that_records_conversations)]
async fn the_tools_delete_what_was_recorded_of_a_call_for_whoever_recorded_it(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let stranger = User::recorder("Alan").await?;
    let called = accepted_call(&app, &ada, &grace, &[&ada, &grace]).await?;
    start_recording(called, &grace, Records::SoundAndTranscript).await?;
    stop_recording(called, &grace).await?;
    let (adas, graces, strangers) = (token(&ada).await?, token(&grace).await?, token(&stranger).await?);

    for (tool, what, table) in [
        ("meeting_recording_delete", "recording", "meeting_recordings"),
        ("meeting_transcript_delete", "transcript", "meeting_transcripts"),
    ] {
        let unread = json!({ "meeting": called.get(), what: "x" });
        assert_eq!(refused(&app, &strangers, tool, unread.clone()).await, NOT_FOUND);
        assert_eq!(refused(&app, &adas, tool, unread.clone()).await, ONLY_WHO_STARTED_IT);
        invalid(&app, &graces, tool, unread).await;
        assert_eq!(count(table).await?, 1);

        let id: i64 = laravel::db::table(table).value("id").await?.unwrap();
        done(&app, &graces, tool, json!({ "meeting": called.get(), what: id })).await;
        assert_eq!(count(table).await?, 0);
    }
    let on_request = json!({ "meeting": called.get(), "kind": 7, "attendee": 7 });
    let withdraw = "meeting_consent_withdraw";
    assert_eq!(refused(&app, &adas, withdraw, on_request).await, ONLY_WHO_STARTED_IT);
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_host_allows_recording_afterwards_by_a_tool_and_takes_it_back(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let review = NewMeeting::titled(Title::parse("Review")?);
    let id = schedule(ada.member(), review).await?.id;
    let token = token(&ada).await?;
    let tool = "meeting_recording_allow";
    let allows = || meeting_column::<bool>(id, "allows_recording");

    let errors = invalid(&app, &token, tool, json!({ "meeting": id.get(), "allowed": "x" })).await;
    assert!(errors["allowed"][0].is_string(), "{errors}");
    assert_eq!(allows().await?, Some(false));

    for (arguments, allowed) in [
        (json!({ "meeting": id.get() }), true),
        (json!({ "meeting": id.get(), "allowed": false }), false),
        (json!({ "meeting": id.get(), "allowed": true }), true),
    ] {
        done(&app, &token, tool, arguments).await;
        assert_eq!(allows().await?, Some(allowed));
    }
    Ok(())
}

/// A call and a huddle have no title: the list tells them apart by their kind, when they were, and who speaks.
#[laravel::test(app = create_app_that_records_conversations)]
async fn the_transcripts_the_holder_may_read_are_listed_by_a_tool(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::recorder("Grace").await?;
    let barred = User::may_do("Barred", &[]).await?;
    let mut transcripts = Vec::new();
    for _ in 0..2 {
        let called = accepted_call(&app, &ada, &grace, &[&ada, &grace]).await?;
        start_recording(called, &grace, Records::Transcript).await?;
        end(called, &ada).await?;
        let transcript: i64 = laravel::db::table("meeting_transcripts")
            .filter(laravel::db::col("meeting_id").eq(called))
            .value("id")
            .await?
            .unwrap();
        transcripts.push((called.get(), transcript));
    }
    let review = NewMeeting::titled(Title::parse("Review")?).allowing_recording();
    let review = schedule(grace.member(), review).await?.id;
    join(review, &grace).await?;
    start_recording(review, &grace, Records::Transcript).await?;
    let tool = "meeting_transcripts_list";

    assert_eq!(
        refused(&app, &token(&barred).await?, tool, json!({ "before_transcript": "x" })).await,
        FORBIDDEN
    );
    let adas = token(&ada).await?;
    invalid(&app, &adas, tool, json!({ "before_transcript": "x" })).await;

    // Ada took part in both calls, and has no part in the review.
    let listed = done(&app, &adas, tool, json!({})).await;
    let shown = |place: usize| {
        (
            listed["transcripts"][place]["meeting"].as_i64(),
            listed["transcripts"][place]["transcript"].as_i64(),
        )
    };
    let [first, second] = transcripts[..] else {
        panic!("two calls")
    };
    assert_eq!(listed["transcripts"].as_array().map(Vec::len), Some(2));
    assert_eq!(shown(0), (Some(second.0), Some(second.1)));
    assert_eq!(shown(1), (Some(first.0), Some(first.1)));
    let newest = &listed["transcripts"][0];
    assert_eq!((&newest["kind"], &newest["title"]), (&json!("call"), &json!(null)));
    assert!(newest["recorded_at"].is_string() && newest["ended_at"].is_string());
    assert_eq!(newest["speakers"], json!([]));

    let older = done(&app, &adas, tool, json!({ "before_transcript": second.1 })).await;
    assert_eq!(older["transcripts"].as_array().map(Vec::len), Some(1));
    assert_eq!(older["transcripts"][0]["transcript"], first.1);
    let graces = done(&app, &token(&grace).await?, tool, json!({})).await;
    assert_eq!(graces["transcripts"].as_array().map(Vec::len), Some(3));
    assert_eq!(
        (&graces["transcripts"][0]["kind"], &graces["transcripts"][0]["title"]),
        (&json!("scheduled"), &json!("Review"))
    );
    Ok(())
}
