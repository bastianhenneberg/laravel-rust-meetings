//! LiveKit, run by the application itself, as the media server: join tokens, its room service and its webhooks.
//!
//! The package speaks LiveKit's open protocol (Apache-2.0) and nothing of LiveKit Cloud: join tokens are JSON Web
//! Tokens (RFC 7519) signed with HS256 by the API key's secret, the room service is Twirp (JSON by `POST` to
//! `/twirp/livekit.RoomService/<method>`), and a webhook carries a token of the same key whose claim `sha256` is the
//! SHA-256 of its body in base64.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::crypto::CryptoProvider;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use laravel::http::client;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::media::{Grants, JoinToken, MediaEvent, MediaServer, RoomName, RoomOptions, Source, WebhookRejected};
use crate::{Attendee, JOIN_TOKEN_SECONDS};

/// How long a token the package signs for its own call to the room service lasts.
const ADMIN_TOKEN_SECONDS: i64 = 60;

/// How long the package waits for the room service.
const ROOM_SERVICE_SECONDS: i64 = 10;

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
}

impl fmt::Debug for LiveKit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveKit")
            .field("url", &self.client_url)
            .field("key", &self.key)
            .field("secret", &self.secret)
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
        })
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

    /// Calls `method` of LiveKit's room service with `body`, signed for `video`; `404` from it is fine.
    async fn room_service(&self, method: &str, video: Value, body: Value) -> laravel::Result<()> {
        let (token, _) = self.sign("", None, video, ADMIN_TOKEN_SECONDS)?;
        let response = client::post(format!("{}/twirp/livekit.RoomService/{method}", self.api_url))
            .token(token)
            .json(body)
            .timeout(ROOM_SERVICE_SECONDS.seconds())
            .await?;
        if response.successful() || response.status() == 404 {
            return Ok(());
        }
        Err(laravel::Error::msg(format!(
            "LiveKit's {method} answered {}: {}",
            response.status(),
            response.text().chars().take(200).collect::<String>()
        )))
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
fn video_grant(room: &RoomName, grants: &Grants) -> Value {
    let sources: Vec<&str> = grants.publish.iter().copied().map(source_name).collect();
    json!({
        "room": room.as_str(),
        "roomJoin": true,
        "canPublish": !sources.is_empty(),
        "canPublishSources": sources,
        "canSubscribe": grants.subscribe,
        "canPublishData": grants.publish_data,
        "roomAdmin": grants.moderate,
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
        self.room_service(
            "CreateRoom",
            json!({ "roomCreate": true }),
            json!({
                "name": room.as_str(),
                "empty_timeout": options.empty_timeout_seconds,
                "max_participants": options.max_participants,
            }),
        )
        .await
    }

    async fn close_room(&self, room: &RoomName) -> laravel::Result<()> {
        self.room_service(
            "DeleteRoom",
            json!({ "roomCreate": true }),
            json!({ "room": room.as_str() }),
        )
        .await
    }

    async fn remove(&self, room: &RoomName, attendee: Attendee) -> laravel::Result<()> {
        self.room_service(
            "RemoveParticipant",
            json!({ "roomAdmin": true, "room": room.as_str() }),
            json!({ "room": room.as_str(), "identity": attendee.to_string() }),
        )
        .await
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
}

/// What a webhook's body reports; anything the package doesn't act on, or can't read, is [`MediaEvent::Other`].
fn event_of(body: &[u8]) -> MediaEvent {
    let Ok(event) = serde_json::from_slice::<Value>(body) else {
        return MediaEvent::Other;
    };
    let text = |pointer: &str| event.pointer(pointer).and_then(Value::as_str).map(str::to_owned);
    let (Some(kind), Some(room)) = (text("/event"), text("/room/name")) else {
        return MediaEvent::Other;
    };
    let room = RoomName::named(room);
    match (kind.as_str(), text("/participant/identity")) {
        ("participant_joined", Some(identity)) => MediaEvent::Joined { room, identity },
        ("participant_left", Some(identity)) => MediaEvent::Left { room, identity },
        ("room_finished", _) => MediaEvent::Finished { room },
        _ => MediaEvent::Other,
    }
}
