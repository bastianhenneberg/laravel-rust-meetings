//! LiveKit, run by the application itself, as the media server: join tokens, its room service and its webhooks.
//!
//! The package speaks LiveKit's open protocol (Apache-2.0) and nothing of LiveKit Cloud: join tokens are JSON Web
//! Tokens (RFC 7519) signed with HS256 by the API key's secret, the room service is Twirp (JSON by `POST` to
//! `/twirp/livekit.RoomService/<method>`), and a webhook carries a token of the same key whose claim `sha256` is the
//! SHA-256 of its body in base64.
//!
//! It records with LiveKit Egress, a service of its own beside the server: one track egress per microphone, which
//! writes the sound as Ogg/Opus, asked for through `/twirp/livekit.Egress/<method>`.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::crypto::CryptoProvider;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use laravel::http::client;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::media::{
    Capture, CaptureId, CaptureState, Grants, JoinToken, MediaEvent, MediaServer, Microphone, RoomName, RoomNotice,
    RoomOptions, Source, TrackId, WebhookRejected,
};
use crate::{Attendee, Consented, JOIN_TOKEN_SECONDS};

/// How long a token the package signs for its own call to the room service lasts.
const ADMIN_TOKEN_SECONDS: i64 = 60;

/// How long the package waits for an answer of LiveKit's services.
const SERVICE_SECONDS: i64 = 10;

/// An API key's secret, which signs every token: its `Debug` doesn't show it.
#[derive(Clone)]
pub struct ApiSecret(String);

impl ApiSecret {
    /// The secret `secret`, as LiveKit's `keys` configuration holds it.
    #[must_use]
    pub const fn new(secret: String) -> Self {
        Self(secret)
    }
}

impl fmt::Debug for ApiSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiSecret([redacted])")
    }
}

/// A LiveKit server the application runs, by its address and one of its API keys.
///
/// ```no_run
/// use laravel_rust_meetings::{ApiSecret, LiveKit};
///
/// # fn example() -> laravel::Result<()> {
/// let livekit = LiveKit::new(
///     "wss://media.example.com",
///     "meetings",
///     ApiSecret::new(std::env::var("LIVEKIT_API_SECRET")?),
/// )?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct LiveKit {
    client_url: String,
    api_url: String,
    key: String,
    secret: ApiSecret,
    recordings: Option<String>,
}

impl fmt::Debug for LiveKit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveKit")
            .field("url", &self.client_url)
            .field("key", &self.key)
            .field("secret", &self.secret)
            .field("recordings", &self.recordings)
            .finish_non_exhaustive()
    }
}

impl LiveKit {
    /// The LiveKit server at `url`, `wss://…` or `https://…`, with the API key `key` and its `secret`.
    ///
    /// # Errors
    ///
    /// For an address that is neither, an empty key or secret, or a build of `jsonwebtoken` that enables more than
    /// one of its cryptography backends, which can't sign.
    pub fn new(url: &str, key: impl Into<String>, secret: ApiSecret) -> laravel::Result<Self> {
        let url = url.trim_end_matches('/');
        let (client_url, api_url) =
            if let Some(host) = url.strip_prefix("wss://").or_else(|| url.strip_prefix("https://")) {
                (format!("wss://{host}"), format!("https://{host}"))
            } else if let Some(host) = url.strip_prefix("ws://").or_else(|| url.strip_prefix("http://")) {
                (format!("ws://{host}"), format!("http://{host}"))
            } else {
                return Err(laravel::Error::msg(format!(
                    "LiveKit's address starts with wss:// or https://, not {url}"
                )));
            };
        let key = key.into();
        if key.is_empty() || secret.0.is_empty() {
            return Err(laravel::Error::msg("LiveKit needs an API key and its secret"));
        }
        if CryptoProvider::try_get_default().is_none() {
            return Err(laravel::Error::msg(
                "jsonwebtoken has more than one cryptography backend in this build and can't sign",
            ));
        }
        Ok(Self {
            client_url,
            api_url,
            key,
            secret,
            recordings: None,
        })
    }

    /// The same with meetings recorded by LiveKit Egress, which runs beside the server, into `folder` as Egress sees
    /// it, such as `/out/recordings`. Without it, no meeting can be recorded.
    #[must_use]
    pub fn recording_into(mut self, folder: impl Into<String>) -> Self {
        self.recordings = Some(folder.into().trim_end_matches('/').to_owned());
        self
    }

    /// Signs `video` for `identity`, valid for `seconds` from now.
    fn sign(
        &self,
        identity: &str,
        name: Option<&str>,
        video: Value,
        seconds: i64,
    ) -> laravel::Result<(String, Timestamp)> {
        let now = laravel::now().timestamp();
        let expires_at = now.checked_add(seconds.seconds())?;
        let claims = Claims {
            iss: &self.key,
            sub: identity,
            name,
            nbf: now.as_second(),
            exp: expires_at.as_second(),
            video,
        };
        let cannot_sign = |error: jsonwebtoken::errors::Error| {
            laravel::Error::msg(format!("a LiveKit token can't be signed: {error}"))
        };
        let key = EncodingKey::from_secret(self.secret.0.as_bytes()).map_err(cannot_sign)?;
        let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &key).map_err(cannot_sign)?;
        Ok((token, expires_at))
    }

    /// Calls `method` of LiveKit's `service` with `body`, signed for `video`: the text of its answer, or nothing for a
    /// `404`, such as for a room that isn't open.
    async fn call(&self, service: &str, method: &str, video: Value, body: Value) -> laravel::Result<Option<String>> {
        let (token, _) = self.sign("", None, video, ADMIN_TOKEN_SECONDS)?;
        let response = client::post(format!("{}/twirp/livekit.{service}/{method}", self.api_url))
            .token(token)
            .json(body)
            .timeout(SERVICE_SECONDS.seconds())
            .await?;
        if response.status() == 404 {
            return Ok(None);
        }
        // A recording that is over can't be stopped, which is what was asked for.
        if method == "StopEgress" && response.status() == 412 {
            return Ok(None);
        }
        if response.successful() {
            return Ok(Some(response.text().into_owned()));
        }
        Err(laravel::Error::msg(format!(
            "LiveKit's {method} answered {}: {}",
            response.status(),
            response.text().chars().take(200).collect::<String>()
        )))
    }

    /// Who is in `room` now, hidden participants such as a recording egress included.
    async fn identities(&self, room: &RoomName) -> laravel::Result<Vec<String>> {
        let answer = self
            .ask(
                "RoomService",
                "ListParticipants",
                json!({ "roomAdmin": true, "room": room.as_str() }),
                json!({ "room": room.as_str() }),
            )
            .await?;
        Ok(listed(answer.as_ref(), "participants")
            .filter_map(|participant| participant["identity"].as_str().map(str::to_owned))
            .collect())
    }

    /// What `method` answers, as [`call`](Self::call) asks it. An answer that can't be read is an error: taken for an
    /// empty one, it would say that nobody is there or that nothing is recorded.
    async fn ask(&self, service: &str, method: &str, video: Value, body: Value) -> laravel::Result<Option<Value>> {
        let Some(text) = self.call(service, method, video, body).await? else {
            return Ok(None);
        };
        serde_json::from_str::<Map<String, Value>>(&text)
            .map(|answer| Some(Value::Object(answer)))
            .map_err(|error| {
                laravel::Error::msg(format!("LiveKit's {method} gave an answer that can't be read: {error}"))
            })
    }
}

/// The claims of a LiveKit token, as its `ClaimGrants` names them.
#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    sub: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    nbf: i64,
    exp: i64,
    video: Value,
}

/// The claim of a webhook's token the package checks besides its signature, issuer and time.
#[derive(Deserialize)]
struct WebhookClaims {
    sha256: String,
}

/// LiveKit's name of what an attendee may send.
const fn source_name(source: Source) -> &'static str {
    match source {
        Source::Camera => "camera",
        Source::Microphone => "microphone",
        Source::ScreenShare => "screen_share",
        Source::ScreenShareAudio => "screen_share_audio",
    }
}

/// The `video` grant of a join token, as LiveKit's `VideoGrant` names its fields.
///
/// Nobody gets `roomAdmin`, a host neither: with it their browser could take the notice that the meeting is recorded
/// out of the room. What a host decides, the package checks and tells LiveKit itself.
fn video_grant(room: &RoomName, grants: &Grants) -> Value {
    let sources: Vec<&str> = grants.publish.iter().copied().map(source_name).collect();
    json!({
        "room": room.as_str(),
        "roomJoin": true,
        "canPublish": !sources.is_empty(),
        "canPublishSources": sources,
        "canSubscribe": grants.subscribe,
        "canPublishData": grants.publish_data,
    })
}

impl MediaServer for LiveKit {
    fn join_token(
        &self,
        room: &RoomName,
        attendee: Attendee,
        name: &str,
        grants: &Grants,
    ) -> impl Future<Output = laravel::Result<JoinToken>> + Send {
        let signed = self
            .sign(
                &attendee.to_string(),
                Some(name),
                video_grant(room, grants),
                JOIN_TOKEN_SECONDS,
            )
            .map(|(token, expires_at)| JoinToken::new(self.client_url.clone(), token, expires_at));
        std::future::ready(signed)
    }

    async fn open_room(&self, room: &RoomName, options: &RoomOptions) -> laravel::Result<()> {
        self.call(
            "RoomService",
            "CreateRoom",
            json!({ "roomCreate": true }),
            json!({
                "name": room.as_str(),
                "empty_timeout": options.empty_timeout_seconds,
                "max_participants": options.max_participants,
            }),
        )
        .await
        .map(drop)
    }

    async fn close_room(&self, room: &RoomName) -> laravel::Result<()> {
        self.call(
            "RoomService",
            "DeleteRoom",
            json!({ "roomCreate": true }),
            json!({ "room": room.as_str() }),
        )
        .await
        .map(drop)
    }

    async fn remove(&self, room: &RoomName, attendee: Attendee) -> laravel::Result<()> {
        self.call(
            "RoomService",
            "RemoveParticipant",
            json!({ "roomAdmin": true, "room": room.as_str() }),
            json!({ "room": room.as_str(), "identity": attendee.to_string() }),
        )
        .await
        .map(drop)
    }

    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        let token = authorization.ok_or(WebhookRejected)?;
        let token = token.strip_prefix("Bearer ").unwrap_or(token);
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[&self.key]);
        validation.set_required_spec_claims(&["exp", "iss"]);
        validation.validate_nbf = true;
        let key = DecodingKey::from_secret(self.secret.0.as_bytes())
            .ok()
            .ok_or(WebhookRejected)?;
        let claims = jsonwebtoken::decode::<WebhookClaims>(token, &key, &validation)
            .ok()
            .ok_or(WebhookRejected)?
            .claims;
        let digest = STANDARD.encode(Sha256::digest(body));
        if !laravel_rust_support::same_hash(&claims.sha256, &digest) {
            return Err(WebhookRejected);
        }
        Ok(event_of(body))
    }

    fn can_record(&self) -> bool {
        self.recordings.is_some()
    }

    async fn announce(&self, room: &RoomName, notice: &RoomNotice) -> laravel::Result<()> {
        self.call(
            "RoomService",
            "UpdateRoomMetadata",
            json!({ "roomAdmin": true, "room": room.as_str() }),
            json!({ "room": room.as_str(), "metadata": serde_json::to_string(notice)? }),
        )
        .await
        .map(drop)
    }

    async fn open_rooms(&self, rooms: &[RoomName]) -> laravel::Result<Vec<RoomName>> {
        let names: Vec<&str> = rooms.iter().map(RoomName::as_str).collect();
        let answer = self
            .ask(
                "RoomService",
                "ListRooms",
                json!({ "roomList": true }),
                json!({ "names": names }),
            )
            .await?
            .ok_or_else(|| laravel::Error::msg("LiveKit's ListRooms answered 404"))?;
        Ok(listed(Some(&answer), "rooms")
            .filter_map(|room| room["name"].as_str())
            .map(RoomName::named)
            .collect())
    }

    async fn microphones(&self, room: &RoomName) -> laravel::Result<Vec<Microphone>> {
        let answer = self
            .ask(
                "RoomService",
                "ListParticipants",
                json!({ "roomAdmin": true, "room": room.as_str() }),
                json!({ "room": room.as_str() }),
            )
            .await?;
        Ok(listed(answer.as_ref(), "participants")
            .flat_map(microphones_of)
            .collect())
    }

    async fn start_recording(
        &self,
        room: &RoomName,
        track: &TrackId,
        file: &str,
        _consent: &Consented,
    ) -> laravel::Result<CaptureId> {
        let folder = self
            .recordings
            .as_ref()
            .ok_or_else(|| laravel::Error::msg("LiveKit has no folder for recordings"))?;
        let answer = self
            .ask(
                "Egress",
                "StartTrackEgress",
                json!({ "roomRecord": true }),
                json!({
                    "room_name": room.as_str(),
                    "track_id": track.as_str(),
                    "file": { "filepath": format!("{folder}/{file}"), "disable_manifest": true },
                }),
            )
            .await?;
        answer
            .as_ref()
            .and_then(|egress| text_of(egress, "egress_id", "egressId"))
            .map(CaptureId::new)
            .ok_or_else(|| laravel::Error::msg("LiveKit started no recording: the room or the track is gone"))
    }

    async fn captures(&self, room: &RoomName) -> laravel::Result<Vec<Capture>> {
        let answer = self
            .ask(
                "Egress",
                "ListEgress",
                json!({ "roomRecord": true }),
                json!({ "room_name": room.as_str(), "active": true }),
            )
            .await?;
        // A `404` isn't an empty list but a server without the service: what it records isn't known.
        let answer = answer.ok_or_else(|| laravel::Error::msg("LiveKit's Egress service isn't there"))?;
        let settled = laravel::now().timestamp().as_nanosecond() - i128::from(EGRESS_JOINS_SECONDS) * 1_000_000_000;
        let items: Vec<&Value> = listed(Some(&answer), "items").collect();
        // LiveKit keeps an egress whose worker died as active for ever: one that should long be in the room as a
        // participant of its own and isn't records nothing.
        let long_ago = |egress: &Value| last_heard_of(egress).is_some_and(|heard| heard < settled);
        let present = if items.iter().any(|egress| long_ago(egress)) {
            self.identities(room).await?
        } else {
            Vec::new()
        };
        Ok(items
            .into_iter()
            .filter(|egress| {
                !long_ago(egress)
                    || text_of(egress, "egress_id", "egressId").is_some_and(|id| present.iter().any(|who| who == id))
            })
            .filter_map(capture_of)
            .collect())
    }

    async fn stop_recording(&self, capture: &CaptureId) -> laravel::Result<()> {
        self.call(
            "Egress",
            "StopEgress",
            json!({ "roomRecord": true }),
            json!({ "egress_id": capture.as_str() }),
        )
        .await
        .map(drop)
    }
}

/// The entries of the list `name` in LiveKit's `answer`.
fn listed<'a>(answer: Option<&'a Value>, name: &str) -> impl Iterator<Item = &'a Value> {
    answer.and_then(|answer| answer[name].as_array()).into_iter().flatten()
}

/// The text of a field: LiveKit's services name it as its protocol does, its webhooks in camel case.
fn text_of<'a>(value: &'a Value, protocol: &str, camel: &str) -> Option<&'a str> {
    value[protocol]
        .as_str()
        .or_else(|| value[camel].as_str())
        .filter(|text| !text.is_empty())
}

/// The microphones of a participant as LiveKit lists them; none of a participant the package didn't let in.
fn microphones_of(participant: &Value) -> Vec<Microphone> {
    let Some(attendee) = participant["identity"]
        .as_str()
        .and_then(|identity| identity.parse().ok())
    else {
        return Vec::new();
    };
    listed(Some(participant), "tracks")
        .filter(|track| track["source"] == "MICROPHONE")
        .filter_map(|track| track["sid"].as_str())
        .map(|sid| Microphone {
            attendee,
            track: TrackId::new(sid),
        })
        .collect()
}

/// The recording `egress` tells of, when it is one of a single track.
fn capture_of(egress: &Value) -> Option<Capture> {
    Some(Capture {
        id: CaptureId::new(text_of(egress, "egress_id", "egressId")?),
        track: TrackId::new(text_of(&egress["track"], "track_id", "trackId")?),
    })
}

/// How long an egress may take to join its room once LiveKit heard of it.
const EGRESS_JOINS_SECONDS: i64 = 60;

/// When LiveKit last heard of `egress`, in nanoseconds: when it started or last changed, whichever is later; nothing
/// when it doesn't say.
fn last_heard_of(egress: &Value) -> Option<i128> {
    [("started_at", "startedAt"), ("updated_at", "updatedAt")]
        .into_iter()
        .filter_map(|(protocol, camel)| {
            let value = &egress[protocol];
            let value = if value.is_null() { &egress[camel] } else { value };
            value
                .as_str()
                .and_then(|text| text.parse().ok())
                .or_else(|| value.as_i64().map(i128::from))
        })
        .filter(|nanoseconds| *nanoseconds > 0)
        .max()
}

/// What a webhook says of an egress; nothing while it only prepares or winds down.
fn captured(egress: &Value) -> Option<MediaEvent> {
    let state = match egress["status"].as_str()? {
        "EGRESS_ACTIVE" => CaptureState::Active {
            since: text_of(egress, "started_at", "startedAt")
                .and_then(|nanoseconds| nanoseconds.parse().ok())
                .filter(|nanoseconds| *nanoseconds > 0)
                .and_then(|nanoseconds| Timestamp::from_nanosecond(nanoseconds).ok()),
        },
        "EGRESS_COMPLETE" | "EGRESS_LIMIT_REACHED" => CaptureState::Ended,
        "EGRESS_FAILED" | "EGRESS_ABORTED" => CaptureState::Failed,
        _ => return None,
    };
    Some(MediaEvent::Captured {
        room: RoomName::named(text_of(egress, "room_name", "roomName")?),
        capture: capture_of(egress)?,
        state,
    })
}

/// What a webhook's body reports; anything the package doesn't act on, or can't read, is [`MediaEvent::Other`].
fn event_of(body: &[u8]) -> MediaEvent {
    let Ok(event) = serde_json::from_slice::<Value>(body) else {
        return MediaEvent::Other;
    };
    if let Some(egress) = event.get("egressInfo") {
        return captured(egress).unwrap_or(MediaEvent::Other);
    }
    let text = |pointer: &str| event.pointer(pointer).and_then(Value::as_str).map(str::to_owned);
    let (Some(kind), Some(room)) = (text("/event"), text("/room/name")) else {
        return MediaEvent::Other;
    };
    let room = RoomName::named(room);
    match (kind.as_str(), text("/participant/identity")) {
        ("participant_joined", Some(identity)) => MediaEvent::Joined { room, identity },
        ("participant_left", Some(identity)) => MediaEvent::Left { room, identity },
        ("track_published", _) if event["track"]["source"] == "MICROPHONE" => MediaEvent::MicrophoneOn { room },
        ("room_finished", _) => MediaEvent::Finished { room },
        _ => MediaEvent::Other,
    }
}
