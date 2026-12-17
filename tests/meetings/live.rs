//! Against a real LiveKit server: it accepts the package's join tokens, opens, empties and closes rooms as the package
//! asks, and the webhooks it really sends pass the package's signature check and change the meeting.
//!
//! Ignored in the suite, and left out of `scripts/concurrency.sh`: it needs a LiveKit server with an API key whose
//! webhooks go to `127.0.0.1:18480`, and its command-line client `lk`. It reads
//!
//! - `LIVEKIT_LIVE_URL`, such as `wss://livekit.example.com`;
//! - `LIVEKIT_LIVE_ENV`, a file of `LIVEKIT_KEY=…` and `LIVEKIT_SECRET=…` lines, readable by its owner only;
//! - `LIVEKIT_LIVE_LK`, the path of `lk`.

use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use laravel::broadcast;
use laravel::http::client;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ApiSecret, Attendee, EndScheduled, LiveKit, MeetingAccount, MeetingsServiceProvider, NewMeeting, RoomName,
    TellMediaServer, join, schedule,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

use crate::common::{meeting_column, participant_column, room_of};
use crate::web::{self, Directory, User};

/// Where the server's webhooks arrive, through an SSH tunnel from the server.
const WEBHOOKS_AT: &str = "127.0.0.1:18480";

struct Live {
    url: String,
    key: String,
    secret: String,
    lk: String,
}

fn live() -> Live {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} names the live LiveKit"));
    let lines = std::fs::read_to_string(var("LIVEKIT_LIVE_ENV")).unwrap();
    let values: HashMap<&str, &str> = lines.lines().filter_map(|line| line.split_once('=')).collect();
    Live {
        url: var("LIVEKIT_LIVE_URL"),
        key: values["LIVEKIT_KEY"].to_owned(),
        secret: values["LIVEKIT_SECRET"].to_owned(),
        lk: var("LIVEKIT_LIVE_LK"),
    }
}

fn create_app() -> Application {
    let live = live();
    let livekit = LiveKit::new(&live.url, live.key, ApiSecret::new(live.secret)).unwrap();
    web::configure_meetings(MeetingsServiceProvider::on(livekit).directory(Directory))
        .refresh_database()
        .create()
}

/// The server's address for the room service.
fn api_url(live: &Live) -> String {
    live.url
        .replacen("wss://", "https://", 1)
        .replacen("ws://", "http://", 1)
}

/// Asks the room service `method` with a token of the test's own that may administer `room`.
async fn room_service(live: &Live, method: &str, room: &str, body: Value) -> Value {
    let now = laravel::now().timestamp().as_second();
    let claims = json!({
        "iss": live.key,
        "nbf": now,
        "exp": now + 60,
        "video": { "roomAdmin": true, "roomList": true, "room": room },
    });
    let token = jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(live.secret.as_bytes()).unwrap(),
    )
    .unwrap();
    client::post(format!("{}/twirp/livekit.RoomService/{method}", api_url(live)))
        .token(token)
        .json(body)
        .await
        .unwrap()
        .json()
        .unwrap()
}

/// The identities in `room` now.
async fn identities_in(live: &Live, room: &str) -> Vec<String> {
    let listed = room_service(live, "ListParticipants", room, json!({ "room": room })).await;
    listed["participants"].as_array().map_or_default(|participants| {
        participants
            .iter()
            .filter_map(|participant| participant["identity"].as_str().map(str::to_owned))
            .collect()
    })
}

/// A webhook as it arrived: its `Authorization` header and its body.
struct Arrived {
    authorization: String,
    body: String,
}

impl Arrived {
    fn event(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

/// Takes the webhooks that arrive at [`WEBHOOKS_AT`], answering each with `200`.
async fn listen() -> mpsc::UnboundedReceiver<Arrived> {
    let listener = TcpListener::bind(WEBHOOKS_AT).await.unwrap();
    let (sender, receiver) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut read = Vec::new();
            let mut buffer = [0_u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut buffer).await.unwrap_or(0);
                if n == 0 {
                    break (String::new(), String::new());
                }
                read.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|line| line.to_lowercase().strip_prefix("content-length:").map(str::to_owned))
                        .and_then(|length| length.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body[..length].to_owned());
                    }
                }
            };
            let authorization = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("authorization")
                        .then(|| value.trim().to_owned())
                })
                .unwrap_or_default();
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n").await;
            if !body.is_empty() && sender.send(Arrived { authorization, body }).is_err() {
                break;
            }
        }
    });
    receiver
}

/// The next webhook of `event` for `room`, passing over the others; fails after 30 seconds.
async fn next(webhooks: &mut mpsc::UnboundedReceiver<Arrived>, event: &str, room: &str) -> Arrived {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let arrived = webhooks.recv().await.unwrap();
            let read = arrived.event();
            if read["event"] == event && read["room"]["name"] == room {
                return arrived;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {event} for {room} within 30 seconds"))
}

/// Hands the webhook to the application as the server sent it.
async fn deliver(app: &Application, arrived: &Arrived) -> TestResponse {
    app.post("/meetings/webhooks/media")
        .header("authorization", arrived.authorization.clone())
        .header("content-type", "application/webhook+json")
        .body(arrived.body.clone())
        .await
}

#[laravel::test(app = create_app)]
#[ignore = "needs a live LiveKit server, see the module's documentation"]
async fn live_livekit_takes_the_tokens_and_its_webhooks_change_the_meeting(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let live = live();
    let mut webhooks = listen().await;
    let ada = User::organizer("Ada").await?;
    let meeting = schedule(ada.member(), NewMeeting::titled(Title::parse("Live")?)).await?;
    let room = room_of(meeting.id).await?;

    let joined = join(meeting.id, &ada).await?;
    let validated = client::get(format!("{}/rtc/validate", api_url(&live)))
        .query([("access_token", joined.token.expose())])
        .await?;
    assert_eq!(validated.status(), 200, "the server refused the package's join token");
    let rooms = room_service(&live, "ListRooms", "", json!({ "names": [room] })).await;
    assert_eq!(
        rooms["rooms"][0]["name"],
        room.as_str(),
        "the package's CreateRoom made no room"
    );
    assert_eq!(rooms["rooms"][0]["max_participants"], 100);
    // A host's browser holds this token: it must not be able to take the notice of a recording out of the room.
    let rewritten = client::post(format!(
        "{}/twirp/livekit.RoomService/UpdateRoomMetadata",
        api_url(&live)
    ))
    .token(joined.token.expose())
    .json(json!({ "room": room, "metadata": "{}" }))
    .await?;
    assert_eq!(rewritten.status(), 401, "a host's join token administers the room");

    let identity = Attendee::Member(ada.member()).to_string();
    let mut client = tokio::process::Command::new(&live.lk)
        .args([
            "room",
            "join",
            "--legacy-auth",
            "--url",
            &live.url,
            "--identity",
            &identity,
            &room,
        ])
        .env("LIVEKIT_API_KEY", &live.key)
        .env("LIVEKIT_API_SECRET", &live.secret)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let came = next(&mut webhooks, "participant_joined", &room).await;
    assert_eq!(identities_in(&live, &room).await, std::slice::from_ref(&identity));
    deliver(&app, &came).await.assert_no_content();
    assert_eq!(
        participant_column::<bool>(meeting.id, ada.member(), "is_present").await?,
        Some(true)
    );
    let mut forged = Arrived {
        authorization: came.authorization.clone(),
        body: came.body.replacen(&identity, "p:999999", 1),
    };
    deliver(&app, &forged).await.assert_status(401);
    forged.body = came.body.clone();
    forged.authorization = format!("{}x", came.authorization);
    deliver(&app, &forged).await.assert_status(401);

    app.job(TellMediaServer::remove(
        RoomName::named(room.clone()),
        Attendee::Member(ada.member()),
    ))
    .await
    .assert_succeeded();
    let went = next(&mut webhooks, "participant_left", &room).await;
    deliver(&app, &went).await.assert_no_content();
    assert_eq!(identities_in(&live, &room).await, [] as [std::string::String; 0]);
    assert_eq!(
        participant_column::<bool>(meeting.id, ada.member(), "is_present").await?,
        Some(false)
    );
    assert!(
        participant_column::<Timestamp>(meeting.id, ada.member(), "left_at")
            .await?
            .is_some()
    );
    let _ = client.kill().await;

    app.job(TellMediaServer::close(RoomName::named(room.clone())))
        .await
        .assert_succeeded();
    let finished = next(&mut webhooks, "room_finished", &room).await;
    deliver(&app, &finished).await.assert_no_content();
    assert_eq!(meeting_column::<Timestamp>(meeting.id, "ended_at").await?, None);
    queue.assert_pushed_where::<EndScheduled>(|job| job.job().meeting_id() == meeting.id);
    Ok(())
}
