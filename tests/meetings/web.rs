//! A small application with the chat and meetings: the meetings' routes under `/meetings`, their channels, accounts
//! that may do some of it, a directory, and a media server that keeps what it was asked.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use laravel::auth::{Authenticatable, RememberToken};
use laravel::db::{self, col, values};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{self, create, model};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use std::collections::HashMap;
use std::time::Duration;

use laravel_rust_chat::{ChatAbility, ChatAccount, ChatDirectory, ChatServiceProvider, ChatUser, Member, Profile};
use laravel_rust_meetings::{
    Attendee, Capture, CaptureId, CaptureState, ConsentKind, Consented, Grants, JoinToken, MediaEvent, MediaServer,
    MeetingAbility, MeetingAccount, MeetingDirectory, MeetingId, MeetingUser, MeetingsServiceProvider, Microphone,
    RecordingStore, RoomName, RoomNotice, RoomOptions, Segment, Segments, TrackId, Transcriber, TranscriberError,
    TranscriptId, TranscriptionRequest, WebhookRejected, delete_transcript, withdraw_consent,
};
use serde_json::{Value, json};

laravel::db::migrations!(pub fn migrations = "tests/migrations");

/// The disk the media server writes recordings into.
pub const INBOX: &str = "meeting-inbox";
/// The disk recordings are kept on.
pub const STORE: &str = "meeting-recordings";

/// Both disks of recordings, each an empty folder of this test's own.
pub fn fake_disks() -> (laravel::storage::FakeDisk, laravel::storage::FakeDisk) {
    (
        laravel::storage::fake(INBOX).unwrap(),
        laravel::storage::fake(STORE).unwrap(),
    )
}

/// Where the test application keeps recordings.
pub fn store() -> RecordingStore {
    RecordingStore::new(INBOX, STORE)
}

pub fn configure() -> ApplicationBuilder {
    on_the_database().refresh_database()
}

/// The application on the database as it is, without a transaction around each test: for changes at the same time.
pub fn on_the_database() -> ApplicationBuilder {
    configure_meetings(recording_meetings())
}

/// Meetings that are recorded, written down and kept.
fn recording_meetings() -> MeetingsServiceProvider {
    MeetingsServiceProvider::on(FakeMedia { records: true })
        .directory(Directory)
        .keeping_recordings(store())
        .transcribe_with(FakeTranscriber)
        .privacy_notice("https://example.com/privacy")
}

/// The application that lets calls and huddles be recorded, too, on the database as it is.
pub fn recording_conversations_on_the_database() -> ApplicationBuilder {
    configure_meetings(recording_meetings().recording_calls_and_huddles())
}

/// The application that lets calls and huddles be recorded, too.
pub fn create_app_that_records_conversations() -> Application {
    recording_conversations_on_the_database().refresh_database().create()
}

/// The application that records and keeps, without a transcriber.
pub fn create_app_that_cant_transcribe() -> Application {
    configure_meetings(
        MeetingsServiceProvider::on(FakeMedia { records: true })
            .directory(Directory)
            .keeping_recordings(store()),
    )
    .refresh_database()
    .create()
}

/// The application with `meetings`, on the database as it is.
pub fn configure_meetings(meetings: MeetingsServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>().discover(env!("CARGO_CRATE_NAME"));
        })
        .with_providers(move |providers| {
            providers.add(ChatServiceProvider::new().directory(People));
            providers.add(meetings);
            // Only the page types, as an application generates them: the routes' functions are the application's to
            // write, under the prefix it mounts the routes at.
            #[cfg(feature = "ui")]
            providers.add(laravel_rust_wayfinder::WayfinderServiceProvider::new().except([
                env!("CARGO_CRATE_NAME"),
                "laravel_rust_meetings",
                "laravel_rust_chat",
            ]));
        })
        .with_middleware(|middleware, _| {
            #[cfg(feature = "ui")]
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(Pages));
            });
            #[cfg(not(feature = "ui"))]
            let _ = middleware;
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.prefix("/meetings").group(laravel_rust_meetings::routes::<User>);
                route.prefix("/chat").group(laravel_rust_chat::routes::<User>);
            });
            routing.channels(laravel_rust_meetings::channels::<User>);
        })
        // The disks the media server writes into and recordings are kept on: each test that keeps a file fakes them
        // with `fake_disks`, so that nothing lands in the package's folder.
        .with_config(|config, _| {
            use laravel::config::filesystems::{Filesystems, LocalDisk};
            let filesystems = config.section_mut::<Filesystems>();
            filesystems.add_disk(INBOX, LocalDisk::new("storage/app/meeting-inbox"));
            filesystems.add_disk(STORE, LocalDisk::new("storage/app/meeting-recordings"));
        })
        .with_envs([
            ("SESSION_DRIVER", "memory"),
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "meetings"),
            ("REVERB_APP_KEY", "meetings-key"),
            ("REVERB_APP_SECRET", "meetings-secret"),
            // A test that forgets `broadcast::fake` fails at a port nothing listens on, never at a Reverb that runs.
            ("REVERB_HOST", "127.0.0.1"),
            ("REVERB_PORT", "9"),
        ])
}

/// The page around the meetings' pages, as small as Inertia lets it be.
#[cfg(feature = "ui")]
pub struct Pages;

#[cfg(feature = "ui")]
impl laravel::inertia::Middleware for Pages {
    fn root_view(&self, page: &laravel::inertia::RootPage<'_>) -> laravel::Result<laravel::view::Html> {
        Ok(laravel::view::Html::raw(format!(
            "<html><head>{}</head><body>{}</body></html>",
            page.head(),
            page.body()
        )))
    }
}

pub fn create_app() -> Application {
    configure().create()
}

/// The application on a media server without its recording service.
pub fn create_app_that_cant_record() -> Application {
    configure_meetings(MeetingsServiceProvider::on(FakeMedia { records: false }).directory(Directory))
        .refresh_database()
        .create()
}

/// The application that lets calls and huddles be recorded, on a media server without its recording service.
pub fn create_app_that_cant_record_conversations() -> Application {
    configure_meetings(
        MeetingsServiceProvider::on(FakeMedia { records: false })
            .directory(Directory)
            .recording_calls_and_huddles(),
    )
    .refresh_database()
    .create()
}

/// The application on a media server that records, with nowhere to keep what it records.
#[cfg(feature = "ui")]
pub fn create_app_that_keeps_nothing() -> Application {
    configure_meetings(MeetingsServiceProvider::on(FakeMedia { records: true }).directory(Directory))
        .refresh_database()
        .create()
}

/// An account of the application, which may do with meetings what its `abilities` name, such as `Use,Schedule`.
#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub abilities: String,
}

impl User {
    /// An account called `name` that may do `abilities`.
    pub async fn may_do(name: &str, abilities: &[MeetingAbility]) -> laravel::Result<Self> {
        let abilities: Vec<String> = abilities.iter().map(|ability| format!("{ability:?}")).collect();
        create!(User {
            name: name,
            password: "secret",
            abilities: abilities.join(",")
        })
        .await
    }

    /// An account that may use meetings and write in their chat, and nothing more.
    pub async fn using(name: &str) -> laravel::Result<Self> {
        Self::may_do(name, &[MeetingAbility::Use, MeetingAbility::Chat]).await
    }

    /// An account that may schedule meetings, but not use the chat.
    pub async fn organizer_without_chat(name: &str) -> laravel::Result<Self> {
        create!(User {
            name: name,
            password: "secret",
            abilities: "Use,Schedule,NoChat"
        })
        .await
    }

    /// An account that may schedule meetings and hand out guest links.
    pub async fn organizer(name: &str) -> laravel::Result<Self> {
        use MeetingAbility::{Chat, InviteGuests, Schedule, Use};
        Self::may_do(name, &[Use, Chat, Schedule, InviteGuests]).await
    }
}

impl User {
    /// An account that may schedule meetings, hand out guest links and record.
    pub async fn recorder(name: &str) -> laravel::Result<Self> {
        use MeetingAbility::{Chat, InviteGuests, Record, Schedule, Use};
        Self::may_do(name, &[Use, Chat, Schedule, InviteGuests, Record]).await
    }
}

/// The account called `Assistant` is the [`ASSISTANT`], an AI agent with an account of its own.
impl MeetingAccount for User {
    fn member(&self) -> Member {
        if self.name == "Assistant" {
            ASSISTANT
        } else {
            Member::Person(self.id)
        }
    }

    fn display_name(&self) -> String {
        self.name.clone()
    }

    /// Reads the account's rights from the database, as an application's permissions do.
    async fn may(&self, ability: MeetingAbility) -> laravel::Result<bool> {
        let abilities: Option<String> = db::table("users")
            .filter(col("id").eq(self.id))
            .value("abilities")
            .await?;
        Ok(abilities
            .unwrap_or_default()
            .split(',')
            .any(|granted| granted == format!("{ability:?}")))
    }
}

impl MeetingUser for User {}

/// In the chat, every account may do everything, but one whose abilities name `NoChat`, which may do nothing there: the
/// meetings' tests are about meetings.
impl ChatAccount for User {
    fn member(&self) -> Member {
        MeetingAccount::member(self)
    }

    fn may(&self, _ability: ChatAbility) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(!self.abilities.split(',').any(|granted| granted == "NoChat")))
    }
}

impl ChatUser for User {
    type Account = Self;

    async fn account(member: Member) -> laravel::Result<Option<Self>> {
        match member {
            Member::Person(id) => User::query().find(id).await,
            Member::Agent(_) => User::query().filter(col("name").eq("Assistant")).first().await,
            _ => Ok(None),
        }
    }
}

/// The accounts by their names, in one query, as an application's people.
pub struct People;

impl ChatDirectory for People {
    async fn profiles(&self, members: &[Member]) -> laravel::Result<HashMap<Member, Profile>> {
        let users = User::query().get().await?;
        Ok(users
            .into_iter()
            .map(|user| (MeetingAccount::member(&user), Profile::named(user.name)))
            .filter(|(member, _)| members.contains(member))
            .collect())
    }

    async fn search(&self, _viewer: Member, text: &str, limit: usize) -> laravel::Result<Vec<(Member, Profile)>> {
        let users = User::query().get().await?;
        Ok(users
            .into_iter()
            .filter(|user| user.name.starts_with(text))
            .take(limit)
            .map(|user| (MeetingAccount::member(&user), Profile::named(user.name)))
            .collect())
    }

    fn reachable(&self, _by: Member, members: &[Member]) -> impl Future<Output = laravel::Result<Vec<Member>>> + Send {
        std::future::ready(Ok(members.to_vec()))
    }
}

/// The one agent everyone may invite and call.
pub const ASSISTANT: Member = Member::Agent(1);

/// Takes from `member` the right to use meetings, as the application does; [`let_back_in`] gives it back.
pub async fn bar(member: Member) -> laravel::Result<()> {
    match member {
        Member::Person(id) => change_abilities(id, "Use", "NoUse").await,
        Member::Agent(id) => {
            db::table("barred_agents").insert(values! { agent_id: id }).await?;
            Ok(())
        }
        _ => unreachable!(),
    }
}

/// Gives `member` back the right [`bar`] took.
pub async fn let_back_in(member: Member) -> laravel::Result<()> {
    match member {
        Member::Person(id) => change_abilities(id, "NoUse", "Use").await,
        Member::Agent(id) => {
            db::table("barred_agents")
                .filter(col("agent_id").eq(id))
                .delete()
                .await?;
            Ok(())
        }
        _ => unreachable!(),
    }
}

/// Gives the account `id` the ability `to` in place of `from`.
async fn change_abilities(id: i64, from: &str, to: &str) -> laravel::Result<()> {
    let account = db::table("users").filter(col("id").eq(id));
    let abilities: String = account.clone().value("abilities").await?.unwrap();
    let changed: Vec<&str> = abilities
        .split(',')
        .map(|ability| if ability == from { to } else { ability })
        .collect();
    account.update(values! { abilities: changed.join(",") }).await?;
    Ok(())
}

/// People who may use meetings, and agents that aren't [barred](bar), may be in meetings; of the agents only the
/// [`ASSISTANT`] may be invited and called.
pub struct Directory;

impl MeetingDirectory for Directory {
    async fn admitted(&self, members: &[Member]) -> laravel::Result<Vec<Member>> {
        let people: Vec<i64> = members
            .iter()
            .filter_map(|member| match member {
                Member::Person(id) => Some(*id),
                _ => None,
            })
            .collect();
        let users: Vec<User> = User::query().filter(col("id").is_in(&people)).get().await?;
        let barred: Vec<i64> = db::table("barred_agents").pluck("agent_id").await?;
        let agents = members
            .iter()
            .copied()
            .filter(|member| matches!(member, Member::Agent(id) if !barred.contains(id)));
        Ok(users
            .iter()
            .filter(|user| user.abilities.split(',').any(|granted| granted == "Use"))
            .map(|user| Member::Person(user.id))
            .chain(agents)
            .collect())
    }

    async fn reachable(&self, _by: Member, members: &[Member]) -> laravel::Result<Vec<Member>> {
        let mut reachable = self.admitted(members).await?;
        reachable.retain(|member| matches!(member, Member::Person(_)) || *member == ASSISTANT);
        Ok(reachable)
    }

    /// The accounts whose names contain `name`, by name, as far as [`reachable`](Self::reachable) keeps them.
    async fn search(&self, by: Member, name: &str, limit: usize) -> laravel::Result<Vec<Member>> {
        let users = User::query()
            .filter(col("name").contains(name))
            .order_by("name")
            .get()
            .await?;
        let named: Vec<Member> = users.iter().map(MeetingAccount::member).collect();
        let reachable = self.reachable(by, &named).await?;
        Ok(named
            .into_iter()
            .filter(|member| reachable.contains(member))
            .take(limit)
            .collect())
    }
}

/// What the fake media server was asked, in order, such as `open <room>` or `token <room> p:1 publish=4`.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The signature the fake media server's webhooks carry.
pub const FAKE_SIGNATURE: &str = "signed by the fake";

fn asked() -> MutexGuard<'static, Vec<String>> {
    ASKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the fake media server was asked about `room` so far.
pub fn asked_about(room: &str) -> Vec<String> {
    asked().iter().filter(|line| line.contains(room)).cloned().collect()
}

/// What the fake media server has in a room.
#[derive(Default)]
pub struct FakeRoom {
    /// Whether it is open: opened and not closed since, by the package or as if it closed by itself.
    pub open: bool,
    /// Whether it opens again right after it was asked whether it is open, as for someone who joins just then.
    pub reopens: bool,
    /// Who joins which meeting right after it was asked whether it is open.
    pub joins_when_asked: Option<(MeetingId, User)>,
    /// The microphones that are on.
    pub microphones: Vec<Microphone>,
    /// What it records.
    pub captures: Vec<Capture>,
    /// What everyone in the room is shown.
    pub notice: RoomNotice,
    /// What it refuses: `open`, `announce`, `record`, `captures`, `stop` or `rooms`, saying which rooms are open.
    pub refuses: Option<&'static str>,
    /// The one recording it fails to stop.
    pub keeps: Option<CaptureId>,
    /// Who withdraws their consent in which meeting while the next recording is being started.
    pub withdraws: Option<(MeetingId, Attendee)>,
    /// Whether it records the next track and its answer gets lost on the way.
    pub loses_answer: bool,
    /// The files it wrote.
    pub files: Vec<String>,
    /// How often it was asked to record, refused or not.
    pub requests: usize,
    started: usize,
}

static ROOMS: LazyLock<Mutex<HashMap<String, FakeRoom>>> = LazyLock::new(Mutex::default);

/// What `look` sees or changes in `room` of the fake media server.
pub fn in_room<T>(room: &str, look: impl FnOnce(&mut FakeRoom) -> T) -> T {
    let mut rooms = ROOMS.lock().unwrap_or_else(PoisonError::into_inner);
    look(rooms.entry(room.to_owned()).or_default())
}

/// Fails when `room` refuses `what`.
fn refused(room: &str, what: &str) -> laravel::Result<()> {
    if in_room(room, |room| room.refuses == Some(what)) {
        return Err(laravel::Error::msg(format!("the fake refuses to {what}")));
    }
    Ok(())
}

/// A media server of the tests' own, which shows that the trait is for any media server: it keeps what it was
/// asked, hands out tokens that say what they grant, records nothing but that it does, and reads webhooks as
/// `<event> <room> <identity>`.
pub struct FakeMedia {
    /// Whether it is set up to record.
    pub records: bool,
}

impl MediaServer for FakeMedia {
    fn join_token(
        &self,
        room: &RoomName,
        attendee: Attendee,
        name: &str,
        grants: &Grants,
    ) -> impl Future<Output = laravel::Result<JoinToken>> + Send {
        let line = format!("token {room} {attendee} publish={}", grants.publish.len());
        asked().push(line.clone());
        let expires_at = Timestamp::now() + laravel_rust_meetings::JOIN_TOKEN_SECONDS.seconds();
        std::future::ready(Ok(JoinToken::new(
            "wss://media.test",
            format!("{line} as {name}"),
            expires_at,
        )))
    }

    fn open_room(&self, room: &RoomName, options: &RoomOptions) -> impl Future<Output = laravel::Result<()>> + Send {
        asked().push(format!("open {room} {}", options.max_participants));
        let opened = refused(room.as_str(), "open").map(|()| in_room(room.as_str(), |room| room.open = true));
        std::future::ready(opened)
    }

    fn close_room(&self, room: &RoomName) -> impl Future<Output = laravel::Result<()>> + Send {
        asked().push(format!("close {room}"));
        in_room(room.as_str(), |room| room.open = false);
        std::future::ready(Ok(()))
    }

    fn open_rooms(&self, rooms: &[RoomName]) -> impl Future<Output = laravel::Result<Vec<RoomName>>> + Send {
        let answer = rooms.iter().try_fold(Vec::new(), |mut open, room| {
            asked().push(format!("is open {room}"));
            refused(room.as_str(), "rooms")?;
            let was_open = in_room(room.as_str(), |room| {
                let was_open = room.open;
                room.open |= std::mem::take(&mut room.reopens);
                was_open
            });
            if was_open {
                open.push(room.clone());
            }
            Ok(open)
        });
        let joining: Vec<(MeetingId, User)> = rooms
            .iter()
            .filter_map(|room| in_room(room.as_str(), |room| room.joins_when_asked.take()))
            .collect();
        async move {
            for (id, user) in joining {
                laravel_rust_meetings::join(id, &user).await?;
            }
            answer
        }
    }

    fn remove(&self, room: &RoomName, attendee: Attendee) -> impl Future<Output = laravel::Result<()>> + Send {
        asked().push(format!("remove {room} {attendee}"));
        std::future::ready(Ok(()))
    }

    fn can_record(&self) -> bool {
        self.records
    }

    fn announce(&self, room: &RoomName, notice: &RoomNotice) -> impl Future<Output = laravel::Result<()>> + Send {
        std::future::ready(refused(room.as_str(), "announce").map(|()| {
            asked().push(format!("announce {room} {}", json!(notice)));
            in_room(room.as_str(), |room| room.notice = notice.clone());
        }))
    }

    fn microphones(&self, room: &RoomName) -> impl Future<Output = laravel::Result<Vec<Microphone>>> + Send {
        std::future::ready(Ok(in_room(room.as_str(), |room| room.microphones.clone())))
    }

    async fn start_recording(
        &self,
        room: &RoomName,
        track: &TrackId,
        file: &str,
        consent: &Consented,
    ) -> laravel::Result<CaptureId> {
        assert!(self.records, "it isn't set up to record");
        in_room(room.as_str(), |room| room.requests += 1);
        refused(room.as_str(), "record")?;
        asked().push(format!("record {room} {} {}", track.as_str(), consent.attendee()));
        assert!(file.strip_suffix(".ogg").is_some_and(|name| name.len() == 40), "{file}");
        let withdraws = in_room(room.as_str(), |room| room.withdraws.take());
        if let Some((meeting, attendee)) = withdraws {
            withdraw_consent(meeting, attendee, ConsentKind::Recording).await?;
        }
        let name = room.as_str().to_owned();
        let (id, lost) = in_room(room.as_str(), |room| {
            room.files.push(file.to_owned());
            room.started += 1;
            let id = CaptureId::new(format!("EG_{name}_{}", room.started));
            room.captures.push(Capture {
                id: id.clone(),
                track: track.clone(),
            });
            (id, std::mem::take(&mut room.loses_answer))
        });
        if lost {
            return Err(laravel::Error::msg("the fake's answer got lost"));
        }
        Ok(id)
    }

    fn captures(&self, room: &RoomName) -> impl Future<Output = laravel::Result<Vec<Capture>>> + Send {
        std::future::ready(
            refused(room.as_str(), "captures").map(|()| in_room(room.as_str(), |room| room.captures.clone())),
        )
    }

    fn stop_recording(&self, capture: &CaptureId) -> impl Future<Output = laravel::Result<()>> + Send {
        let room = capture.as_str().split('_').nth(1).unwrap_or_default();
        let kept = in_room(room, |room| room.keeps.as_ref() == Some(capture));
        let stopped = if kept {
            Err(laravel::Error::msg("the fake keeps it"))
        } else {
            refused(room, "stop")
        };
        std::future::ready(stopped.map(|()| {
            asked().push(format!("stop {}", capture.as_str()));
            in_room(room, |room| room.captures.retain(|running| running.id != *capture));
        }))
    }

    fn read_webhook(&self, authorization: Option<&str>, body: &[u8]) -> Result<MediaEvent, WebhookRejected> {
        if authorization != Some(FAKE_SIGNATURE) {
            return Err(WebhookRejected);
        }
        let text = String::from_utf8_lossy(body);
        let words: Vec<&str> = text.split(' ').collect();
        Ok(match words.as_slice() {
            ["joined", room, identity] => MediaEvent::Joined {
                room: RoomName::named(*room),
                identity: (*identity).to_owned(),
            },
            ["left", room, identity] => MediaEvent::Left {
                room: RoomName::named(*room),
                identity: (*identity).to_owned(),
            },
            ["finished", room] => MediaEvent::Finished {
                room: RoomName::named(*room),
            },
            ["microphone", room] => MediaEvent::MicrophoneOn {
                room: RoomName::named(*room),
            },
            [state @ ("active" | "over" | "broken"), room, capture, track] => MediaEvent::Captured {
                room: RoomName::named(*room),
                capture: Capture {
                    id: CaptureId::new(*capture),
                    track: TrackId::new(*track),
                },
                state: match *state {
                    "active" => CaptureState::Active { since: None },
                    "over" => CaptureState::Ended,
                    _ => CaptureState::Failed,
                },
            },
            _ => MediaEvent::Other,
        })
    }
}

/// The answer to a JSON request of `user` (a guest without one), with `body` when there is one.
pub async fn send(
    app: &Application,
    method: &str,
    path: &str,
    user: Option<&User>,
    body: Option<Value>,
) -> TestResponse {
    let request = match method {
        "GET" => app.get(path),
        "POST" => app.post(path),
        "PUT" => app.put(path),
        "DELETE" => app.delete(path),
        _ => unreachable!("{method}"),
    };
    let request = request.header("accept", "application/json");
    let request = match user {
        Some(user) => request.acting_as(user),
        None => request,
    };
    match body {
        Some(body) => request.json(body).await,
        None => request.await,
    }
}

/// The answer to a webhook of the fake media server with `text`.
pub async fn report(app: &Application, text: &str) -> TestResponse {
    app.post("/meetings/webhooks/media")
        .header("authorization", FAKE_SIGNATURE)
        .header("content-type", "text/plain")
        .body(text.to_owned())
        .await
}

/// The application with the meetings' tools for MCP clients, in an area every token reaches, so that the tools alone
/// keep out whoever may not do what they do.
#[cfg(feature = "mcp")]
pub mod mcp {
    use std::sync::Arc;

    use laravel::foundation::ApplicationBuilder;
    use laravel::lang;
    use laravel::testing::TestResponse;
    use laravel::testing::prelude::*;
    use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, HasApiTokens, USER, text};
    use laravel_rust_mcp_access::{
        Access, Agent, Caller, McpAccessServiceProvider, McpArea, McpEntrance, McpHolder, NewToken, Notice, Reach,
        Tool, issue,
    };
    use laravel_rust_meetings::MeetingAccount;
    use laravel_rust_meetings::mcp::MeetingHolder;
    use serde_json::Value;

    use super::{User, asked, configure, recording_conversations_on_the_database};

    /// Writes `line` into the fake media server's log, where a test sees it in order with what the server was asked.
    pub fn note(line: String) {
        asked().push(line);
    }

    pub const FORBIDDEN: &str = "[mcp-access.forbidden] You may not do that.";
    pub const NOT_FOUND: &str = "[mcp-access.not_found] Not found.";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Meetings;

    impl McpArea for Meetings {
        const ALL: &'static [Self] = &[Meetings];

        fn ability(self) -> Ability {
            const MEETINGS: Ability = Ability::new("meetings", text!("Meetings")).preselected();
            MEETINGS
        }
    }

    impl HasApiTokens for User {
        type Key = i64;

        async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
            if kind != USER {
                return Ok(None);
            }
            User::query().find(id).await
        }

        fn token_holder_id(&self) -> i64 {
            self.id
        }

        fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn may_grant(&self, _: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }
    }

    impl McpHolder for User {
        type Area = Meetings;

        fn holder_name(&self) -> String {
            self.name.clone()
        }

        fn may_use_mcp(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn may_reach(&self, _: Meetings, _: Reach<'_>) -> impl Future<Output = laravel::Result<bool>> + Send {
            std::future::ready(Ok(true))
        }

        fn translate(&self, notice: Notice) -> String {
            format!("[{}] {}", notice.key(), notice.english())
        }

        fn speaking<T>(&self, work: impl Future<Output = T> + Send) -> impl Future<Output = T> + Send {
            let german = self.name == "Hilde";
            async move {
                if german {
                    lang::set_locale("de");
                }
                work.await
            }
        }
    }

    /// The account called `Robot` stands for a holder meetings don't know, though it may do everything.
    impl MeetingHolder for User {
        fn meeting_account(&self) -> Option<impl MeetingAccount + '_> {
            (self.name != "Robot").then_some(self)
        }
    }

    pub fn create_app() -> Application {
        with_mcp(configure())
    }

    /// The application with its tools that lets calls and huddles be recorded, too.
    pub fn create_app_that_records_conversations() -> Application {
        with_mcp(recording_conversations_on_the_database().refresh_database())
    }

    /// The application with its tools, in German. It starts in `tests`, without a `lang` of its own: the German is the
    /// package's.
    pub fn german() -> Application {
        with_mcp(
            configure()
                .for_testing(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"))
                .with_envs([("APP_LOCALE", "de")]),
        )
    }

    /// Agents of a server the application trusts, at `/agents/mcp`: the `x-agent` header names the id of the account
    /// they act for, `;read` after it a client that only reads.
    struct Agents;

    impl McpEntrance for Agents {
        type Holder = User;

        const NAME: &'static str = "agents";

        fn tools() -> Vec<Arc<dyn Tool<User>>> {
            laravel_rust_meetings::mcp::tools::<User>(Meetings)
        }

        async fn caller(request: &Request) -> laravel::Result<Option<Caller<User>>> {
            let header = request.header("x-agent").unwrap_or_default();
            let (id, access) = match header.split_once(';') {
                Some((id, "read")) => (id, Access::Read),
                _ => (header, Access::ReadWrite),
            };
            let Ok(id) = id.parse::<i64>() else {
                return Ok(None);
            };
            let user = User::query().find(id).await?;
            Ok(user.map(|user| Caller::new(user, Agent::new("assistant"), access)))
        }
    }

    fn with_mcp(builder: ApplicationBuilder) -> Application {
        builder
            .with_providers(|providers| {
                providers.add(
                    ApiTokensServiceProvider::new::<User>()
                        .prefix("mtg")
                        .abilities(Abilities::new(laravel_rust_mcp_access::abilities::<Meetings>())),
                );
                providers.add(
                    McpAccessServiceProvider::new(laravel_rust_meetings::mcp::tools::<User>(Meetings))
                        .entrance::<Agents>(),
                );
            })
            .with_routing(|routing, _| {
                routing
                    .api(|route| {
                        laravel_rust_mcp_access::routes::<User>(route);
                        laravel_rust_mcp_access::entrance_routes::<Agents>(route, "/agents/mcp");
                    })
                    .api_prefix("");
            })
            .create()
    }

    /// A token of `user` that reads and writes.
    pub async fn token(user: &User) -> laravel::Result<String> {
        issued(user, Access::ReadWrite).await
    }

    /// A token of `user` that only reads.
    pub async fn reading_token(user: &User) -> laravel::Result<String> {
        issued(user, Access::Read).await
    }

    async fn issued(user: &User, access: Access) -> laravel::Result<String> {
        let new = NewToken {
            name: "Agent".to_owned(),
            access,
            areas: vec![Meetings],
            expires_in_days: None,
        };
        Ok(issue(user, new).await?.plain_text_token.expose().to_owned())
    }

    /// A JSON-RPC request as an MCP client sends it.
    pub async fn rpc(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
            .await
    }

    /// The result of calling `tool` with `arguments`.
    pub async fn call(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let response = rpc(
            app,
            token,
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
        .await;
        response.assert_ok();
        response.json()["result"].take()
    }

    /// The answer to an agent of `agent`, as [`Agents`] reads the header, calling `tool` with `arguments`.
    pub async fn call_as_agent(app: &Application, agent: &str, tool: &str, arguments: Value) -> Value {
        let response = app
            .post("/agents/mcp")
            .header("x-agent", agent)
            .header("mcp-protocol-version", "2025-11-25")
            .json(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": tool, "arguments": arguments },
            }))
            .await;
        response.assert_ok();
        response.json()
    }

    /// The structured result of a call that did its work.
    pub async fn done(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let mut result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(false), "{tool}: {result}");
        result["structuredContent"].take()
    }

    /// The text of a call that was refused.
    pub async fn refused(app: &Application, token: &str, tool: &str, arguments: Value) -> String {
        let result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(true), "{tool}: {result}");
        result["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    }

    /// The fields a refused call names, with their messages.
    pub async fn invalid(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
        let mut result = call(app, token, tool, arguments).await;
        assert_eq!(result["isError"], json!(true), "{tool}: {result}");
        result["structuredContent"]["errors"].take()
    }
}

/// What the fake transcriber hears in a sound: segments, from and to in milliseconds from the start of the track.
#[derive(Clone)]
pub enum Heard {
    /// These segments.
    Says(Vec<(u64, u64, &'static str)>),
    /// These segments, a few milliseconds apart, as a service that takes its time.
    Slowly(Vec<(u64, u64, &'static str)>),
    /// Nothing: it is busy for a minute.
    Busy,
    /// Nothing: it can't read the sound.
    Unreadable,
    /// Nothing: the media server wrote an empty file, which no run sends to the transcriber.
    Empty,
    /// The first `after` segments, then it fails.
    BreaksAfter(usize, Vec<(u64, u64, &'static str)>),
    /// The first `after` segments; then `attendee` withdraws their consent to the transcript of `meeting`, and the
    /// rest follow.
    WithdrawnAfter {
        after: usize,
        said: Vec<(u64, u64, &'static str)>,
        meeting: MeetingId,
        attendee: Attendee,
    },
    /// The first `after` segments; then `host` deletes the transcript `transcript` of `meeting`, and the rest follow.
    DeletedAfter {
        after: usize,
        said: Vec<(u64, u64, &'static str)>,
        meeting: MeetingId,
        transcript: TranscriptId,
        host: User,
    },
}

/// What the fake transcriber hears in each sound, by the sound: each test writes sounds that name its room.
static HEARS: LazyLock<Mutex<HashMap<String, Heard>>> = LazyLock::new(Mutex::default);

/// What the fake transcriber was asked: the sound, and from where.
static TRANSCRIBED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// The fake transcriber hears `heard` in `sound`.
pub fn hears(sound: &str, heard: Heard) {
    HEARS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(sound.to_owned(), heard);
}

/// From where the fake transcriber was asked to write down `sound`, in order.
pub fn transcribed(sound: &str) -> Vec<u64> {
    TRANSCRIBED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(asked, _)| asked == sound)
        .map(|(_, from)| *from)
        .collect()
}

/// A transcriber that hears what the test told it to.
pub struct FakeTranscriber;

fn segments(said: &[(u64, u64, &'static str)]) -> Vec<Result<Segment, TranscriberError>> {
    said.iter()
        .map(|(start, end, text)| {
            Segment::new(Duration::from_millis(*start), Duration::from_millis(*end), text)
                .map_err(TranscriberError::Failed)
        })
        .collect()
}

impl Transcriber for FakeTranscriber {
    fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> impl Future<Output = Result<Segments, TranscriberError>> + Send {
        use laravel::stream::StreamExt;
        let sound = String::from_utf8_lossy(&request.sound).into_owned();
        TRANSCRIBED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((sound.clone(), u64::try_from(request.from.as_millis()).unwrap()));
        let heard = HEARS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&sound)
            .cloned()
            .unwrap_or(Heard::Says(Vec::new()));
        let heard: Result<Segments, TranscriberError> = match heard {
            Heard::Says(said) => Ok(Box::pin(laravel::stream::iter(segments(&said)))),
            Heard::Slowly(said) => Ok(Box::pin(laravel::stream::iter(segments(&said)).then(|segment| async {
                tokio::time::sleep(Duration::from_millis(5)).await;
                segment
            }))),
            Heard::Busy => Err(TranscriberError::Busy {
                retry_after: Duration::from_secs(60),
            }),
            Heard::Unreadable => Err(TranscriberError::Unreadable("not a sound".to_owned())),
            Heard::Empty => Err(TranscriberError::Failed(laravel::Error::msg(
                "an empty file reached the transcriber",
            ))),
            Heard::BreaksAfter(after, said) => {
                let mut items = segments(&said[..after]);
                items.push(Err(TranscriberError::Failed(laravel::Error::msg(
                    "the service went away",
                ))));
                Ok(Box::pin(laravel::stream::iter(items)))
            }
            Heard::WithdrawnAfter {
                after,
                said,
                meeting,
                attendee,
            } => {
                let first = laravel::stream::iter(segments(&said[..after]));
                let rest = segments(&said[after..]);
                let withdrawal = laravel::stream::once(async move {
                    withdraw_consent(meeting, attendee, ConsentKind::Transcript).await?;
                    Ok::<_, laravel::Error>(())
                })
                .filter_map(|withdrawn| async move {
                    withdrawn.err().map(|error| Err(TranscriberError::Failed(error)))
                });
                Ok(Box::pin(first.chain(withdrawal).chain(laravel::stream::iter(rest))))
            }
            Heard::DeletedAfter {
                after,
                said,
                meeting,
                transcript,
                host,
            } => {
                let first = laravel::stream::iter(segments(&said[..after]));
                let rest = segments(&said[after..]);
                let deletion =
                    laravel::stream::once(async move { delete_transcript(meeting, transcript, &host).await })
                        .filter_map(|deleted| async move {
                            deleted.err().map(|error| Err(TranscriberError::Failed(error)))
                        });
                Ok(Box::pin(first.chain(deletion).chain(laravel::stream::iter(rest))))
            }
        };
        std::future::ready(heard)
    }
}
