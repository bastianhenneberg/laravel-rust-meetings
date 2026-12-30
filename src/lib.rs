//! Meetings for Laravel for Rust applications: huddles in a conversation of the chat, scheduled meetings and calls, for
//! people, AI agents and guests, on a media server the application runs, such as LiveKit.
//!
//! Early release: the API may still change before 1.0. Versions follow semver, so a change that breaks your code
//! comes with a new minor version (0.x) and a note in CHANGELOG.md. Report vulnerabilities privately as described in
//! [SECURITY.md].
//!
//! [SECURITY.md]: https://github.com/bastianhenneberg/laravel-rust-meetings/blob/main/SECURITY.md
//!
//! Every change goes through one function, which a route, an MCP tool and the application's own code all call: it runs
//! in one transaction, locks the meeting, reads what its checks need, checks, writes and tells the application by an
//! [event](MeetingCreated), which is broadcast once the transaction commits.
//!
//! ```no_run
//! use laravel_rust_chat::{Member, Title};
//! use laravel_rust_meetings::NewMeeting;
//!
//! # async fn example(ada: impl laravel_rust_meetings::MeetingAccount) -> laravel::Result<()> {
//! let review = NewMeeting::titled(Title::parse("Sprint review")?).with_members([Member::Person(2)]);
//! let meeting = laravel_rust_meetings::schedule(ada.member(), review).await?;
//!
//! let joined = laravel_rust_meetings::join(meeting.id, &ada).await?;
//! // The browser connects to `joined.token.url` with `joined.token.expose()`.
//! # Ok(())
//! # }
//! ```
//!
//! The media server is a [`MediaServer`]; the one the package brings is [`LiveKit`], run by the application itself. A
//! browser connects to it directly with a token the package signs, and the media server reports who came and went by
//! a signed webhook. Sound and pictures never pass the application.
//!
//! A refusal and a validation error answer in the current language, German from the package's `lang/de.json`, and an
//! application's own `lang/<locale>.json` wins. Their text comes through `lang::get!`, and like it, a function that may
//! answer with one panics outside a running application: call it in a request, a console command, a job or a test of
//! the application.
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

mod allowing;
mod application;
mod attending;
mod calls;
mod consents;
mod conversation;
mod creating;
mod events;
mod expiring;
mod finding;
mod forgetting;
mod guests;
mod http;
mod jobs;
mod kept;
mod listing;
mod livekit;
mod locking;
#[cfg(feature = "mcp")]
pub mod mcp;
mod media;
mod meeting;
mod messages;
mod provider;
mod rechecking;
mod recordings;
mod refused;
mod reports;
mod restoring;
mod rows;
mod sealing;
mod settings;
mod storing;
mod transcribing;
mod transcripts;
#[cfg(feature = "ui")]
mod ui;

pub use allowing::{allow_recording, disallow_recording};
pub use application::{MeetingAbility, MeetingAccount, MeetingDirectory, MeetingUser};
pub use attending::{CallAnswer, JOIN_TOKEN_SECONDS, Joined, answer_call, end, hang_up, invite, join, remove};
pub use calls::{CallDirection, PlacedCall, calls_of, see_missed_calls, unseen_missed_calls};
pub use consents::{
    Consent, ConsentAnswer, ConsentKind, Consented, give_consent, withdraw_consent, withdraw_consent_for,
};
pub use conversation::send_message;
pub use creating::{
    HUDDLE_ANNOUNCED_TO_AT_MOST, MAX_INVITED_AT_ONCE, MAX_MEETING_HOURS, MAX_MONTHS_AHEAD, NewMeeting, RING_SECONDS,
    Started, call, schedule, start_huddle,
};
pub use events::{
    AttendanceExpired, AttendeeJoined, AttendeeLeft, CallAnswered, ChatOpened, ConsentChanged, GuestAnswered,
    GuestWaiting, HostReplaced, Invited, MeetingCreated, MeetingDeleted, MeetingEnded, MissedCallsSeen,
    ParticipantRemoved, RecordingAccessed, RecordingAllowed, RecordingDeleted, RecordingEnded, RecordingResumed,
    RecordingStarted, RecordingUnavailable, TrackLost, TrackRecordingEnded, TrackRecordingStarted, TranscriptAccessed,
    TranscriptDeleted, TranscriptLinesDeleted, TranscriptPartFailed, TranscriptReady,
};
pub use expiring::PruneMeetings;
pub use finding::{MAX_NAME_SEARCH_CHARS, NameSearch, NameSearchInvalid, PEOPLE_FOUND, find_people};
pub use forgetting::ForgetMember;
pub use guests::{
    GuestName, GuestNameInvalid, MAX_GUEST_NAME_CHARS, admit, arrive, guest_join, guest_state, guests_of,
    meeting_for_guests, turn_away,
};
pub use http::guests::MAX_GUEST_LINK_HOURS;
pub use jobs::{
    EndScheduled, KEPT_OPEN_MINUTES, MarkMissed, NoteMissedCall, ROOM_ASKED_AFTER_MINUTES, SweepMeetings,
    TellMediaServer,
};
pub use kept::{KeptRecording, KeptState, RECORDINGS_PER_PAGE, all_recordings, delete_recording, recordings_of};
pub use listing::{PER_PAGE, Present, Shelf, meeting, meetings_of, ringing_for};
pub use livekit::{ApiSecret, LiveKit};
pub use media::{
    Capture, CaptureId, CaptureState, Grants, JoinToken, MediaEvent, MediaServer, Microphone, Recorded, RoomName,
    RoomNotice, RoomOptions, Source, TrackId, WebhookRejected,
};
pub use meeting::{
    Attendee, AttendeeInvalid, CallState, Guest, GuestId, GuestState, Meeting, MeetingId, MeetingKind, Participant,
    Role,
};
pub use messages::*;
pub use provider::MeetingsServiceProvider;
pub use rechecking::RecheckRooms;
pub use recordings::{
    Recording, RecordingId, RecordingState, Records, SweepRecordings, SyncRecording, start_recording, stop_recording,
};
pub use refused::{NotNow, Refused};
pub use restoring::{Erased, Erasure, erase_again};
pub use rows::{HUDDLE_OR_CALL_HOURS, UNTOUCHED_DAYS};
pub use settings::{MeetingSettings, change_settings, settings_of};
pub use storing::{PruneRecordings, RecordingStore, RetentionDays, RetentionInvalid, StoreRecordings};
pub use transcribing::{
    Language, Segment, Segments, TranscribeTrack, Transcriber, TranscriberError, TranscriptionRequest,
};
pub use transcripts::{
    MAX_LINE_CHARS, MAX_QUERY_CHARS, PruneTranscripts, Speaker, TRANSCRIPT_HITS_PER_PAGE, TRANSCRIPTS_PER_PAGE,
    Transcript, TranscriptHit, TranscriptId, TranscriptLine, TranscriptStatus, all_transcripts, clock,
    delete_transcript, read_transcript, search_transcripts, transcript_text, transcripts_of,
};
#[cfg(feature = "ui")]
pub use ui::{LIVEKIT_CLIENT, assert_ui_current};

use laravel::auth::Authenticate;
use laravel::broadcast::Channels;
use laravel::http::middleware::{LimitBody, PreventRequestForgery, Throttle};
use laravel::prelude::*;

/// The account the routes serve: a [`MeetingUser`], and with the feature `ui` an account of the chat too, whose
/// conversation of the meeting the room shows beside the videos.
#[cfg(feature = "ui")]
pub trait MeetingRoutesUser: MeetingUser + laravel_rust_chat::ChatUser {}

#[cfg(feature = "ui")]
impl<U: MeetingUser + laravel_rust_chat::ChatUser> MeetingRoutesUser for U {}

/// The account the routes serve: a [`MeetingUser`], and with the feature `ui` an account of the chat too, whose
/// conversation of the meeting the room shows beside the videos.
#[cfg(not(feature = "ui"))]
pub trait MeetingRoutesUser: MeetingUser {}

#[cfg(not(feature = "ui"))]
impl<U: MeetingUser> MeetingRoutesUser for U {}

/// How often one address may ask to join as a guest, against a lobby flooded with names.
const ARRIVALS_PER_MINUTE: u32 = 10;

/// How often a person may search for whom to invite in a minute: the search asks again for each pause of 200 ms in
/// typing, so a few names typed slowly, with corrections, ask more than 60 times.
const PEOPLE_SEARCHES_PER_MINUTE: u32 = 120;

/// The meetings' routes for the accounts `U`, answered as JSON, for an application to mount under a prefix of its
/// choice:
///
/// ```ignore
/// routing.web(|route| route.prefix("/meetings").group(laravel_rust_meetings::routes::<User>));
/// ```
///
/// Each route for signed-in accounts asks first whether the account [may use](MeetingAbility::Use) meetings and do
/// what it does, then whether they take part in the meeting it names, and only then reads its input: everyone else
/// hears `403` or `404`, as for a meeting that isn't there.
///
/// Two groups are for clients without a session:
///
/// - `/guests/…` opens only with the signed address of a guest link, which a host hands out: `410` once it ran out.
/// - `POST /webhooks/media` takes the media server's reports, and only with its signature: `401` without.
///
/// An application that can switch meetings off while it runs mounts [`attendee_routes`] behind that switch and
/// [`media_server_routes`] beside it, under the same prefix.
pub fn routes<U: MeetingRoutesUser>(route: &mut Router) {
    attendee_routes::<U>(route);
    media_server_routes(route);
}

/// The part of [`routes`] for whoever takes part in meetings, signed in or as a guest.
pub fn attendee_routes<U: MeetingRoutesUser>(route: &mut Router) {
    use MeetingAbility::{Chat, InviteGuests, Record, Schedule, Use};
    use http::{Allows, meetings, recordings, transcripts};

    route
        .middleware(Authenticate)
        .middleware(Allows::<U>::to(Use))
        .middleware(LimitBody::bytes(http::BODY_LIMIT))
        .group(|route| {
            #[cfg(feature = "ui")]
            route.get("", http::pages::index::<U>);
            #[cfg(not(feature = "ui"))]
            route.get("", meetings::index::<U>);
            route
                .post("", meetings::store::<U>)
                .middleware(Allows::<U>::to(Schedule));
            route.post("/huddles", meetings::store_huddle::<U>);
            #[cfg(feature = "ui")]
            route.get("/calls", http::pages::calls::<U>);
            #[cfg(not(feature = "ui"))]
            route.get("/calls", meetings::calls::<U>);
            route.post("/calls", meetings::store_call::<U>);
            route.post("/calls/seen", meetings::store_calls_seen::<U>);
            route.get("/settings", meetings::settings::<U>);
            route.put("/settings", meetings::update_settings::<U>);
            route
                .get("/people", meetings::people::<U>)
                .middleware(Throttle::per_minute(PEOPLE_SEARCHES_PER_MINUTE).bucket("meetings.people"));
            #[cfg(feature = "ui")]
            route.get("/recordings", http::pages::recordings::<U>);
            #[cfg(not(feature = "ui"))]
            route.get("/recordings", recordings::all::<U>);
            #[cfg(feature = "ui")]
            route.get("/transcripts", http::pages::transcripts::<U>);
            #[cfg(not(feature = "ui"))]
            route.get("/transcripts", transcripts::search::<U>);
            #[cfg(feature = "ui")]
            route.get("/{meeting}", http::pages::show::<U>);
            #[cfg(feature = "ui")]
            route.get("/{meeting}/room", http::pages::room::<U>);
            #[cfg(not(feature = "ui"))]
            route.get("/{meeting}", meetings::show::<U>);
            route.post("/{meeting}/token", meetings::store_token::<U>);
            route.put("/{meeting}/answer", meetings::update_answer::<U>);
            route.post("/{meeting}/participants", meetings::store_participants::<U>);
            route
                .post("/{meeting}/messages", meetings::store_message::<U>)
                .middleware(Allows::<U>::to(Chat));
            route.delete("/{meeting}/participants/{member}", meetings::destroy_participant::<U>);
            route.post("/{meeting}/hang-up", meetings::store_hang_up::<U>);
            route.post("/{meeting}/end", meetings::store_end::<U>);
            route
                .post("/{meeting}/recording", meetings::store_recording::<U>)
                .middleware(Allows::<U>::to(Record));
            // Whoever hosts may stop it, also who took over from a host that may record.
            route.delete("/{meeting}/recording", meetings::destroy_recording::<U>);
            route
                .put(
                    "/{meeting}/recording/permission",
                    meetings::update_recording_permission::<U>,
                )
                .middleware(Allows::<U>::to(Record));
            route
                .delete(
                    "/{meeting}/recording/permission",
                    meetings::destroy_recording_permission::<U>,
                )
                .middleware(Allows::<U>::to(Record));
            route
                .post("/{meeting}/guest-link", meetings::store_guest_link::<U>)
                .middleware(Allows::<U>::to(InviteGuests));
            route.get("/{meeting}/guests", meetings::guests::<U>);
            route.put("/{meeting}/guests/{guest}/admission", meetings::update_admission::<U>);
            route.delete("/{meeting}/guests/{guest}/admission", meetings::destroy_admission::<U>);
            route.put("/{meeting}/consents/{kind}", meetings::update_consent::<U>);
            route.delete("/{meeting}/consents/{kind}", meetings::destroy_consent::<U>);
            route.delete(
                "/{meeting}/participants/{member}/consents/{kind}",
                recordings::destroy_member_consent::<U>,
            );
            route.delete(
                "/{meeting}/guests/{guest}/consents/{kind}",
                recordings::destroy_guest_consent::<U>,
            );
            route.get("/{meeting}/recordings", recordings::index::<U>);
            route.get("/{meeting}/recordings/{recording}/audio", recordings::show_audio::<U>);
            route.delete("/{meeting}/recordings/{recording}", recordings::destroy::<U>);
            route.get("/{meeting}/transcripts", transcripts::index::<U>);
            route.get("/{meeting}/transcripts/{transcript}", transcripts::show::<U>);
            route.get("/{meeting}/transcripts/{transcript}/text", transcripts::show_text::<U>);
            route.delete("/{meeting}/transcripts/{transcript}", transcripts::destroy::<U>);
        });
    guest_routes(route);
}

/// The guests' routes, whose signed address lets a request in.
fn guest_routes(route: &mut Router) {
    use http::guests;

    route
        .without_middleware::<PreventRequestForgery>()
        .middleware(LimitBody::bytes(http::BODY_LIMIT))
        .group(|route| {
            route.get("/guests/{meeting}", guests::show);
            route
                .post("/guests/{meeting}", guests::store)
                .middleware(Throttle::per_minute(ARRIVALS_PER_MINUTE).bucket("meetings.guests"));
            route.get("/guests/{meeting}/{guest}", guests::state);
            route.post("/guests/{meeting}/{guest}/token", guests::store_token);
            route.put("/guests/{meeting}/{guest}/consents", guests::update_consent);
        });
}

/// The part of [`routes`] the media server reports to.
///
/// It has to be there even while the application has meetings switched off: the reports say who left the rooms that end
/// then, and whoever comes back into one with a token from before is taken out again.
pub fn media_server_routes(route: &mut Router) {
    route
        .without_middleware::<PreventRequestForgery>()
        .middleware(LimitBody::bytes(http::BODY_LIMIT))
        .group(|route| {
            route.post("/webhooks/media", http::webhook::store);
        });
}

/// The meetings' channels for the accounts `U`, for an application's `routes/channels.rs`:
///
/// ```ignore
/// pub fn routes(channel: &mut Channels) {
///     laravel_rust_meetings::channels::<User>(channel);
/// }
/// ```
///
/// - `meetings.members.person.{id}` (private): what happens in the person's meetings, such as a call that rings for
///   them, a guest who waits for them as a host, or a meeting that ended.
pub fn channels<U: MeetingUser>(channel: &mut Channels) {
    channel.private("meetings.members.person.{person}", http::channels::person::<U>);
}
