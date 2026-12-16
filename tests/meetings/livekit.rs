//! LiveKit as the media server: the tokens it accepts, its room service, and the signature of its webhooks. The real
//! server's side of it is `live.rs`; here the tokens are read back with the secret, and the room service is faked.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use laravel::broadcast;
use laravel::http::Method;
use laravel::http::client;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ApiSecret, Attendee, LiveKit, MeetingAccount, MeetingId, MeetingsServiceProvider, NewMeeting, RoomName,
    TellMediaServer, join, schedule,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::common::{participant_column, room_of};
use crate::web::{self, Directory, User};

const KEY: &str = "meetings-test";
const SECRET: &str = "a-secret-of-the-tests-that-is-long-enough";

fn livekit() -> LiveKit {
    LiveKit::new("https://livekit.test", KEY, ApiSecret::new(SECRET.to_owned())).unwrap()
}

fn create_app() -> Application {
    web::configure_meetings(MeetingsServiceProvider::on(livekit()).directory(Directory))
        .refresh_database()
        .create()
}

/// The claims of `token`, signed with the tests' secret; fails for any other signature.
fn claims_of(token: &str) -> Value {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[KEY]);
    validation.validate_nbf = true;
    jsonwebtoken::decode::<Value>(
        token,
        &DecodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        &validation,
    )
    .unwrap()
    .claims
}

/// The claims of the token a request to the room service carried.
fn bearer_claims(request: &client::Request) -> Value {
    claims_of(
        request
            .header("authorization")
            .unwrap()
            .strip_prefix("Bearer ")
            .unwrap(),
    )
}

async fn review_of(ada: &User) -> laravel::Result<MeetingId> {
    Ok(schedule(ada.member(), NewMeeting::titled(Title::parse("Review")?))
        .await?
        .id)
}

#[laravel::test(app = create_app)]
async fn a_join_token_names_the_attendee_and_grants_what_their_role_may(_app: Application) -> laravel::Result<()> {
    let _http = client::fake();
    let ada = User::organizer("Ada").await?;
    let id = review_of(&ada).await?;

    let joined = join(id, &ada).await?;

    let claims = claims_of(joined.token.expose());
    assert_eq!(joined.token.url, "wss://livekit.test");
    assert_eq!(claims["sub"], format!("p:{}", ada.id));
    assert_eq!(claims["name"], "Ada");
    assert_eq!(claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap(), 60);
    assert_eq!(
        claims["video"],
        json!({
            "room": room_of(id).await?,
            "roomJoin": true,
            "canPublish": true,
            "canPublishSources": ["camera", "microphone", "screen_share", "screen_share_audio"],
            "canSubscribe": true,
            "canPublishData": true,
            "roomAdmin": true,
        })
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn each_join_opens_the_room_and_a_failing_room_service_doesnt_stop_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let http = client::fake().with("livekit.test/*", 503).prevent_stray_requests();
    let ada = User::organizer("Ada").await?;
    let id = review_of(&ada).await?;
    let room = room_of(id).await?;

    join(id, &ada).await?;
    join(id, &ada).await?;

    http.assert_sent_count(2);
    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.url() == "https://livekit.test/twirp/livekit.RoomService/CreateRoom"
            && request.data() == json!({ "name": room, "empty_timeout": 300, "max_participants": 100 })
            && bearer_claims(request)["video"] == json!({ "roomCreate": true })
    });
    Ok(())
}

#[laravel::test(app = create_app)]
async fn the_media_server_is_told_to_close_a_room_and_to_take_someone_out(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("*/DeleteRoom", 404)
        .with("*/RemoveParticipant", 200)
        .prevent_stray_requests();
    let room = RoomName::named("room-of-the-tests");

    app.job(TellMediaServer::close(room.clone())).await.assert_succeeded();
    app.job(TellMediaServer::remove(
        room,
        Attendee::Member(laravel_rust_chat::Member::Agent(3)),
    ))
    .await
    .assert_succeeded();

    http.assert_sent(|request| {
        request.url().ends_with("/DeleteRoom")
            && request.data() == json!({ "room": "room-of-the-tests" })
            && bearer_claims(request)["video"] == json!({ "roomCreate": true })
    });
    http.assert_sent(|request| {
        request.url().ends_with("/RemoveParticipant")
            && request.data() == json!({ "room": "room-of-the-tests", "identity": "a:3" })
            && bearer_claims(request)["video"] == json!({ "roomAdmin": true, "room": "room-of-the-tests" })
    });
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_room_service_that_fails_lets_the_job_try_again(app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("*", 500);

    app.job(TellMediaServer::close(RoomName::named("room")))
        .await
        .assert_failed();
    Ok(())
}

/// A webhook token of `key` and `secret` for `body`, valid for `seconds` from now.
fn signature(body: &str, key: &str, secret: &str, seconds: i64) -> String {
    let now = laravel::now().timestamp().as_second();
    let claims = json!({
        "iss": key,
        "nbf": now,
        "exp": now + seconds,
        "sha256": STANDARD.encode(Sha256::digest(body.as_bytes())),
    });
    jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
    )
    .unwrap()
}

/// LiveKit's webhook that `identity` joined `room`.
fn joined_body(room: &str, identity: &str) -> String {
    json!({
        "event": "participant_joined",
        "room": { "name": room, "sid": "RM_x" },
        "participant": { "identity": identity, "sid": "PA_x" },
        "id": "EV_x",
        "createdAt": "1766000000",
    })
    .to_string()
}

async fn webhook(app: &Application, body: &str, authorization: Option<String>) -> TestResponse {
    let request = app
        .post("/meetings/webhooks/media")
        .header("content-type", "application/webhook+json");
    let request = match authorization {
        Some(authorization) => request.header("authorization", authorization),
        None => request,
    };
    request.body(body.to_owned()).await
}

#[laravel::test(app = create_app)]
async fn a_webhook_signed_by_the_key_is_kept(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let id = review_of(&ada).await?;
    let body = joined_body(&room_of(id).await?, &format!("p:{}", ada.id));

    webhook(&app, &body, Some(signature(&body, KEY, SECRET, 300)))
        .await
        .assert_no_content();

    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(true)
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_webhook_whose_signature_doesnt_hold_is_refused(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let id = review_of(&ada).await?;
    let body = joined_body(&room_of(id).await?, &format!("p:{}", ada.id));
    let unsigned = {
        let header = STANDARD.encode(r#"{"alg":"none","typ":"JWT"}"#);
        let now = laravel::now().timestamp().as_second();
        let digest = STANDARD.encode(Sha256::digest(body.as_bytes()));
        let claims = STANDARD.encode(json!({ "iss": KEY, "exp": now + 300, "sha256": digest }).to_string());
        format!("{header}.{claims}.")
    };
    let not_yet = {
        let now = laravel::now().timestamp().as_second();
        let digest = STANDARD.encode(Sha256::digest(body.as_bytes()));
        let claims = json!({ "iss": KEY, "nbf": now + 600, "exp": now + 900, "sha256": digest });
        jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap()
    };

    let refused = [
        None,
        Some(String::new()),
        Some("Bearer nonsense".to_owned()),
        Some(signature(&body, KEY, "another-secret-that-is-long-enough-too", 300)),
        Some(signature(&body, "another-key", SECRET, 300)),
        Some(signature(&body, KEY, SECRET, -120)),
        Some(signature(&format!("{body} "), KEY, SECRET, 300)),
        Some(unsigned),
        Some(not_yet),
    ];
    for authorization in refused {
        webhook(&app, &body, authorization.clone()).await.assert_status(401);
    }

    assert_eq!(
        participant_column::<bool>(id, ada.member(), "is_present").await?,
        Some(false)
    );
    Ok(())
}

#[laravel::test(app = create_app)]
async fn a_webhook_with_the_bearer_prefix_is_read_too(app: Application) -> laravel::Result<()> {
    let body = json!({ "event": "room_started", "room": { "name": "elsewhere" } }).to_string();

    webhook(
        &app,
        &body,
        Some(format!("Bearer {}", signature(&body, KEY, SECRET, 300))),
    )
    .await
    .assert_no_content();
    Ok(())
}

#[test]
fn neither_the_secret_nor_a_token_shows_in_debug_output() {
    let secret = ApiSecret::new(SECRET.to_owned());
    let token =
        laravel_rust_meetings::JoinToken::new("wss://x", "the-token".to_owned(), laravel::time::Timestamp::UNIX_EPOCH);

    for shown in [format!("{secret:?}"), format!("{:?}", livekit()), format!("{token:?}")] {
        assert!(!shown.contains(SECRET), "{shown}");
        assert!(!shown.contains("the-token"), "{shown}");
    }
    assert_eq!(token.expose(), "the-token");
}

#[test]
fn livekit_takes_a_websocket_or_https_address_and_a_key_with_its_secret() {
    let secret = || ApiSecret::new(SECRET.to_owned());

    LiveKit::new("wss://media.example.com/", KEY, secret()).unwrap();
    LiveKit::new("http://127.0.0.1:7880", KEY, secret()).unwrap();
    let refusal = |livekit: laravel::Result<LiveKit>| livekit.unwrap_err().to_string();
    assert!(refusal(LiveKit::new("ftp://media.example.com", KEY, secret())).contains("wss://"));
    assert!(refusal(LiveKit::new("wss://media.example.com", "", secret())).contains("API key"));
    assert!(
        refusal(LiveKit::new(
            "wss://media.example.com",
            KEY,
            ApiSecret::new(String::new())
        ))
        .contains("API key")
    );
}
