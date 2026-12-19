//! LiveKit as the media server: the tokens it accepts, its room service, and the signature of its webhooks. The real
//! server's side of it is `live.rs`; here the tokens are read back with the secret, and the room service is faked.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use laravel::broadcast;
use laravel::http::Method;
use laravel::http::client;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    ApiSecret, Attendee, ConsentKind, LiveKit, MeetingAccount, MeetingId, MeetingsServiceProvider, NewMeeting,
    ROOM_ASKED_AFTER_MINUTES, Records, RoomName, StoreRecordings, SweepMeetings, SyncRecording, TellMediaServer,
    give_consent, join, schedule, start_huddle, start_recording,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::common::{group_of, meeting_column, participant_column, room_of};
use crate::web::{self, Directory, User};

const KEY: &str = "meetings-test";
const SECRET: &str = "a-secret-of-the-tests-that-is-long-enough";

fn livekit() -> LiveKit {
    LiveKit::new("https://livekit.test", KEY, ApiSecret::new(SECRET.to_owned())).unwrap()
}

fn create_app_that_records() -> Application {
    web::configure_meetings(
        MeetingsServiceProvider::on(livekit().recording_into("/out/recordings/"))
            .directory(Directory)
            .keeping_recordings(web::store()),
    )
    .refresh_database()
    .create()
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
async fn a_join_token_names_the_attendee_and_gives_a_host_no_hold_on_the_room(
    _app: Application,
) -> laravel::Result<()> {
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

/// A meeting Ada hosts, which she joined and which is recorded with her consent.
async fn recorded_by(ada: &User) -> laravel::Result<MeetingId> {
    let review = NewMeeting::titled(Title::parse("Review")?).allowing_recording();
    let id = schedule(ada.member(), review).await?.id;
    join(id, ada).await?;
    give_consent(id, Attendee::Member(ada.member()), ConsentKind::Recording).await?;
    start_recording(id, ada, Records::Sound).await?;
    Ok(id)
}

async fn track(column: &str) -> laravel::Result<Option<String>> {
    laravel::db::table("meeting_recording_tracks").value(column).await
}

#[laravel::test(app = create_app_that_records)]
async fn a_recording_is_shown_by_the_room_and_records_microphones_alone(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let http = client::fake()
        .with(
            "*/ListParticipants",
            json!({ "participants": [
                { "identity": format!("p:{}", ada.id), "tracks": [
                    { "sid": "TR_camera", "type": "VIDEO", "source": "CAMERA" },
                    { "sid": "TR_microphone", "type": "AUDIO", "source": "MICROPHONE" },
                    { "sid": "TR_shared", "type": "AUDIO", "source": "SCREEN_SHARE_AUDIO" },
                ] },
                { "identity": "EG_someone", "tracks": [{ "sid": "TR_other", "source": "MICROPHONE" }] },
            ] }),
        )
        .with(
            "*/StartTrackEgress",
            json!({ "egress_id": "EG_1", "status": "EGRESS_STARTING" }),
        )
        .with(
            "*/ListEgress",
            json!({ "items": [{ "egress_id": "EG_1", "track": { "track_id": "TR_microphone" } }] }),
        )
        .with("*/UpdateRoomMetadata", json!({}))
        .with("*/CreateRoom", json!({}));
    let id = recorded_by(&ada).await?;
    let room = room_of(id).await?;

    app.job(SyncRecording::of(id)).await.assert_succeeded();

    let file = track("file").await?.unwrap();
    assert_eq!(track("capture_id").await?.as_deref(), Some("EG_1"));
    let egresses = http
        .sent()
        .iter()
        .filter(|request| request.url().ends_with("/StartTrackEgress"))
        .count();
    assert_eq!(egresses, 1);
    http.assert_sent(|request| {
        request.url() == "https://livekit.test/twirp/livekit.Egress/StartTrackEgress"
            && bearer_claims(request)["video"] == json!({ "roomRecord": true })
            && request.data()
                == json!({
                    "room_name": room,
                    "track_id": "TR_microphone",
                    "file": { "filepath": format!("/out/recordings/{file}"), "disable_manifest": true },
                })
    });
    http.assert_sent(|request| {
        request.url().ends_with("/UpdateRoomMetadata")
            && bearer_claims(request)["video"] == json!({ "roomAdmin": true, "room": room })
            && request.data()
                == json!({
                    "room": room,
                    "metadata": json!({
                        "recording": {
                            "records": "sound",
                            "attendees": [format!("p:{}", ada.id)],
                            "transcribed": [],
                            "interrupted": false,
                        }
                    })
                        .to_string(),
                })
    });
    http.assert_sent(|request| {
        request.url().ends_with("/ListEgress") && request.data() == json!({ "room_name": room, "active": true })
    });
    Ok(())
}

#[laravel::test(app = create_app_that_records)]
async fn a_recording_that_is_over_already_counts_as_stopped(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let http = client::fake()
        .with(
            "*/ListEgress",
            json!({ "items": [{ "egressId": "EG_9", "track": { "trackId": "TR_9" } }] }),
        )
        .with("*/StopEgress", 412)
        .with("*", json!({}));
    let id = recorded_by(&ada).await?;

    app.job(SyncRecording::of(id)).await.assert_succeeded();

    http.assert_sent(|request| {
        request.url().ends_with("/StopEgress")
            && request.data() == json!({ "egress_id": "EG_9" })
            && bearer_claims(request)["video"] == json!({ "roomRecord": true })
    });
    Ok(())
}

#[laravel::test(app = create_app_that_records)]
async fn livekits_reports_of_a_microphone_and_an_egress_are_read(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let _http = client::fake()
        .with("*/ListParticipants", json!({ "participants": [] }))
        .with("*/ListEgress", json!({}));
    let ada = User::recorder("Ada").await?;
    let id = recorded_by(&ada).await?;
    let room = room_of(id).await?;
    let consent: i64 = laravel::db::table("meeting_consents").value("id").await?.unwrap();
    let recording: i64 = laravel::db::table("meeting_recordings").value("id").await?.unwrap();
    laravel::db::table("meeting_recording_tracks")
        .insert(laravel::db::values! {
            recording_id: recording, consent_id: consent, state: "starting", media_track_id: "TR_1",
            open_track_id: "TR_1", file: "x.ogg", created_at: laravel::now().timestamp(),
        })
        .await?;
    let send = async |body: Value| {
        let body = body.to_string();
        let signed = signature(&body, KEY, SECRET, 300);
        webhook(&app, &body, Some(signed)).await.assert_no_content();
    };
    let egress = |event: &str, status: &str| {
        json!({ "event": event, "egressInfo": {
            "egressId": "EG_1", "roomName": room, "status": status, "startedAt": "1766000000000000000",
            "track": { "roomName": room, "trackId": "TR_1" },
        } })
    };
    let published = |source: &str| {
        json!({
            "event": "track_published",
            "room": { "name": room },
            "participant": { "identity": format!("p:{}", ada.id) },
            "track": { "sid": "TR_1", "source": source },
        })
    };
    let before = queue.pushed::<SyncRecording>().len();

    send(published("SCREEN_SHARE_AUDIO")).await;
    assert_eq!(queue.pushed::<SyncRecording>().len(), before);
    send(published("MICROPHONE")).await;
    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);

    send(egress("egress_started", "EGRESS_STARTING")).await;
    assert_eq!(track("state").await?.as_deref(), Some("starting"));
    send(egress("egress_updated", "EGRESS_ACTIVE")).await;
    assert_eq!(track("state").await?.as_deref(), Some("recording"));
    let since: Option<Timestamp> = laravel::db::table("meeting_recording_tracks")
        .value("started_at")
        .await?;
    assert_eq!(since, Some(Timestamp::from_second(1_766_000_000)?));
    send(egress("egress_ended", "EGRESS_COMPLETE")).await;
    assert_eq!(track("state").await?.as_deref(), Some("ended"));
    send(egress("egress_ended", "EGRESS_FAILED")).await;
    assert_eq!(track("state").await?.as_deref(), Some("failed"));
    Ok(())
}

#[laravel::test(app = create_app_that_records)]
async fn an_aborted_egress_failed(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let _http = client::fake()
        .with("*/ListParticipants", microphone_of(&ada))
        .with("*/StartTrackEgress", json!({ "egress_id": "EG_1" }))
        .with(
            "*/ListEgress",
            json!({ "items": [{ "egress_id": "EG_1", "track": { "track_id": "TR_1" } }] }),
        )
        .with("*", json!({}));
    let id = recorded_by(&ada).await?;
    app.job(SyncRecording::of(id)).await.assert_succeeded();
    assert_eq!(track("state").await?.as_deref(), Some("recording"));
    let body = json!({ "event": "egress_ended", "egressInfo": {
        "egressId": "EG_1", "roomName": room_of(id).await?, "status": "EGRESS_ABORTED", "track": { "trackId": "TR_1" },
    } })
    .to_string();

    webhook(&app, &body, Some(signature(&body, KEY, SECRET, 300)))
        .await
        .assert_no_content();

    assert_eq!(track("state").await?.as_deref(), Some("failed"));
    Ok(())
}

/// LiveKit's answer that `user` is in the room with a microphone on.
#[laravel::test(app = create_app_that_records)]
async fn an_egress_whose_worker_died_ends_its_track_and_the_microphone_is_asked_for_anew(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let listed = |seconds_ago: i128| {
        let started = laravel::now().timestamp().as_nanosecond() - seconds_ago * 1_000_000_000;
        json!({ "items": [{
            "egressId": "EG_1",
            "status": "EGRESS_ACTIVE",
            "startedAt": started.to_string(),
            "track": { "trackId": "TR_1" },
        }] })
    };
    let in_room = |egress: bool| {
        let mut participants = microphone_of(&ada);
        if egress {
            participants["participants"]
                .as_array_mut()
                .unwrap()
                .push(json!({ "identity": "EG_1", "tracks": [] }));
        }
        participants
    };
    let _http = client::fake()
        .with("*/ListParticipants", in_room(false))
        .with("*/ListEgress", listed(0))
        .with("*/StartTrackEgress", json!({ "egressId": "EG_1" }))
        .with("*", json!({}));
    let id = recorded_by(&ada).await?;
    app.job(SyncRecording::of(id)).await.assert_succeeded();
    assert_eq!(track("state").await?.as_deref(), Some("recording"));
    // In the room as a participant of its own, an egress records however long ago LiveKit heard of it.
    let _http = client::fake()
        .with("*/ListParticipants", in_room(true))
        .with("*/ListEgress", listed(300))
        .with("*", json!({}));
    app.job(SyncRecording::of(id)).await.assert_succeeded();
    assert_eq!(track("state").await?.as_deref(), Some("recording"));

    // Its worker died: LiveKit still lists it as active, and it isn't in the room any more. What it starts next it
    // lists from then on.
    let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (on_start, on_list) = (std::sync::Arc::clone(&started), std::sync::Arc::clone(&started));
    let both = {
        let mut both = listed(300);
        let mut new = listed(0)["items"][0].clone();
        new["egressId"] = json!("EG_2");
        both["items"].as_array_mut().unwrap().push(new);
        both
    };
    let dead = listed(300);
    let http = client::fake()
        .with("*/ListParticipants", in_room(false))
        .with("*/ListEgress", move |_: &client::Request| {
            if on_list.load(std::sync::atomic::Ordering::SeqCst) {
                both.clone()
            } else {
                dead.clone()
            }
        })
        .with("*/StartTrackEgress", move |_: &client::Request| {
            on_start.store(true, std::sync::atomic::Ordering::SeqCst);
            json!({ "egressId": "EG_2" })
        })
        .with("*", json!({}));
    let states = async || -> laravel::Result<Vec<String>> {
        laravel::db::table("meeting_recording_tracks")
            .order_by("id")
            .pluck("state")
            .await
    };
    app.job(SyncRecording::of(id)).await.assert_succeeded();
    assert_eq!(states().await?, ["ended", "recording"]);
    queue.assert_pushed::<StoreRecordings>();

    // However often it runs after, the dead one is neither asked again nor told to stop: LiveKit would hold the run
    // up until it gave up.
    for _ in 0..5 {
        app.job(SyncRecording::of(id)).await.assert_succeeded();
    }
    assert_eq!(states().await?, ["ended", "recording"]);
    assert!(!http.sent().iter().any(|request| request.url().ends_with("/StopEgress")));
    let starts = http
        .sent()
        .iter()
        .filter(|request| request.url().ends_with("/StartTrackEgress"))
        .count();
    assert_eq!(starts, 1);
    assert!(started.load(std::sync::atomic::Ordering::SeqCst));
    Ok(())
}

fn microphone_of(user: &User) -> Value {
    json!({ "participants": [
        { "identity": format!("p:{}", user.id), "tracks": [{ "sid": "TR_1", "source": "MICROPHONE" }] },
    ] })
}

/// Runs the job of a recording while `ListEgress` answers `answer`, and fails unless the job does: what LiveKit
/// records isn't known then, and nothing may be started on top of it.
async fn fails_when_the_list_is(app: &Application, answer: impl Into<client::FakeHandler>) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::recorder("Ada").await?;
    let http = client::fake()
        .with("*/ListParticipants", microphone_of(&ada))
        .with("*/ListEgress", answer)
        .with("*", json!({}));
    let id = recorded_by(&ada).await?;

    app.job(SyncRecording::of(id)).await.assert_failed();

    assert!(
        !http
            .sent()
            .iter()
            .any(|request| request.url().ends_with("/StartTrackEgress"))
    );
    assert_eq!(track("state").await?, None);
    Ok(())
}

#[laravel::test(app = create_app_that_records)]
async fn a_missing_egress_service_isnt_an_empty_list(app: Application) -> laravel::Result<()> {
    fails_when_the_list_is(&app, 404).await
}

#[laravel::test(app = create_app_that_records)]
async fn an_answer_that_cant_be_read_isnt_an_empty_list(app: Application) -> laravel::Result<()> {
    fails_when_the_list_is(&app, "<html>Bad gateway</html>").await
}

/// Two huddles of Ada's that she joined, open for longer than the sweep waits; and their rooms. They start in the past
/// rather than the clock moving on: the room service's tokens are checked against the real time.
async fn two_huddles(app: &Application) -> laravel::Result<[(MeetingId, String); 2]> {
    let now = Timestamp::now();
    app.travel_to(now - (ROOM_ASKED_AFTER_MINUTES + 1).minutes());
    let ada = User::using("Ada").await?;
    let mut huddles = Vec::new();
    for _ in 0..2 {
        let conversation = group_of(&ada, &[]).await?;
        let id = start_huddle(conversation, ada.member()).await?.meeting.id;
        join(id, &ada).await?;
        huddles.push((id, room_of(id).await?));
    }
    app.travel_to(now);
    Ok([huddles.remove(0), huddles.remove(0)])
}

#[laravel::test(app = create_app)]
async fn the_sweep_asks_livekit_which_rooms_are_open_and_ends_the_others(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let [(open, open_room), (closed, closed_room)] = two_huddles(&app).await?;
    let http = client::fake()
        .with(
            "*/ListRooms",
            json!({ "rooms": [{ "name": open_room, "num_participants": 1 }] }),
        )
        .prevent_stray_requests();

    app.job(SweepMeetings::default()).await.assert_succeeded();

    assert_eq!(meeting_column::<Timestamp>(open, "ended_at").await?, None);
    assert!(meeting_column::<Timestamp>(closed, "ended_at").await?.is_some());
    http.assert_sent(|request| {
        request.url() == "https://livekit.test/twirp/livekit.RoomService/ListRooms"
            && request.data() == json!({ "names": [open_room, closed_room] })
            && bearer_claims(request)["video"] == json!({ "roomList": true })
    });
    http.assert_sent(|request| request.data() == json!({ "names": [closed_room] }));
    http.assert_sent_count(2);
    Ok(())
}

// A room service that can't be found says nothing about the rooms: taken for an empty list, it would end every huddle.
#[laravel::test(app = create_app)]
async fn a_room_list_livekit_doesnt_give_ends_no_huddle(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let [(first, _), (second, _)] = two_huddles(&app).await?;
    let http = client::fake().with("*/ListRooms", 404).prevent_stray_requests();

    app.job(SweepMeetings::default()).await.assert_succeeded();

    assert_eq!(meeting_column::<Timestamp>(first, "ended_at").await?, None);
    assert_eq!(meeting_column::<Timestamp>(second, "ended_at").await?, None);
    http.assert_sent_count(1);
    Ok(())
}
