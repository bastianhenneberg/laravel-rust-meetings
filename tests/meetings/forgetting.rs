//! Forgetting a member whose account is gone: they are recorded no more, whatever they consented to, and leave every
//! meeting.

use std::sync::Mutex;

use laravel::broadcast;
use laravel::db::{self, col, values};
use laravel::event::{self, Event, listener};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    Attendee, CallState, ConsentAnswer, ConsentChanged, ConsentKind, EndScheduled, ForgetMember, GuestName,
    HostReplaced, MeetingAccount, MeetingDeleted, MeetingEnded, MeetingId, NewMeeting, ParticipantRemoved,
    PruneMeetings, PruneRecordings, PruneTranscripts, RecordingDeleted, Records, SyncRecording, TellMediaServer,
    TranscriptDeleted, arrive, call, end, give_consent, join, remove, schedule, start_recording, stop_recording,
};

use crate::common::{count, meeting_column, participant_column, room_of};
use crate::kept::files;
use crate::scene::{Scene, attending, states, withdrawn_tracks};
use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
use crate::web::{self, ASSISTANT, Heard, STORE, User, asked_about};

/// The rooms of the meetings where the application's listener fails once a participant is out.
static FAILING: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[listener(at_dispatch)]
pub async fn fails_where_told(event: Event<ParticipantRemoved>) -> laravel::Result<()> {
    let room = room_of(event.meeting_id).await?;
    if FAILING.lock().unwrap().contains(&room) {
        return Err(laravel::Error::msg("the application's listener fails"));
    }
    Ok(())
}

/// The rooms where a request under way gives the consent again, right after it was withdrawn.
static AGAIN: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[listener]
pub async fn consents_again(event: Event<ConsentChanged>) -> laravel::Result<()> {
    let room = room_of(event.meeting_id).await?;
    let again = {
        let mut again = AGAIN.lock().unwrap();
        let mine = again.contains(&room) && event.answer == ConsentAnswer::Withdrawn;
        again.retain(|other| *other != room || !mine);
        mine
    };
    if again {
        give_consent(event.meeting_id, event.attendee, ConsentKind::Recording).await?;
    }
    Ok(())
}

fn create_app_with_a_listener() -> Application {
    web::configure()
        .with_events(|events, _| {
            events.discover(env!("CARGO_CRATE_NAME"));
        })
        .create()
}

async fn role(id: MeetingId, member: Member) -> laravel::Result<Option<String>> {
    participant_column(id, member, "role").await
}

async fn forget(app: &Application, user: &User) {
    app.job(ForgetMember::new(user.member())).await.assert_succeeded();
}

async fn plain(by: &User, others: &[&User]) -> laravel::Result<MeetingId> {
    let meeting = NewMeeting::titled(Title::parse("Plain")?)
        .with_members(others.iter().map(|other| MeetingAccount::member(*other)));
    Ok(schedule(by.member(), meeting).await?.id)
}

#[laravel::test(app = web::create_app)]
async fn a_member_who_is_gone_is_recorded_no_more_and_all_of_theirs_is_marked(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let (ada, grace) = (attending(&scene.ada), attending(&scene.grace));
    scene.microphone(ada, "ada");
    scene.microphone(grace, "grace");
    scene.consents(ada).await?;
    scene.consents(grace).await?;
    // A recording that is over, and the one that runs while the account goes.
    scene.starts(&app).await?;
    stop_recording(scene.id, &scene.ada).await?;
    scene.sync(&app).await;
    scene.starts(&app).await?;
    db::table("users").filter(col("id").eq(scene.grace.id)).delete().await?;
    let before = queue.pushed::<SyncRecording>().len();

    forget(&app, &scene.grace).await;

    assert!(queue.pushed::<SyncRecording>().len() > before);
    queue.assert_pushed_where::<TellMediaServer>(|told| told.removes() == Some(grace));
    scene.sync(&app).await;
    // Until the media server took them out, they may turn on another microphone.
    scene.microphone(grace, "another");
    scene.sync(&app).await;
    assert_eq!(scene.recorded(), ["ada"]);
    assert_eq!(scene.shown(), Some(vec![ada]));
    assert_eq!(states().await?, ["ended", "ended", "recording", "ended"]);
    assert_eq!(withdrawn_tracks().await?, 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn every_meeting_is_left_once_those_that_are_over_too(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let planned = NewMeeting::titled(Title::parse("Planned")?)
        .with_members([scene.grace.member()])
        .allowing_recording();
    let planned = schedule(scene.ada.member(), planned).await?.id;
    let past = plain(&scene.ada, &[&scene.grace]).await?;
    end(past, &scene.ada).await?;
    scene.consents(attending(&scene.grace)).await?;
    laravel_rust_meetings::give_consent(planned, attending(&scene.grace), ConsentKind::Transcript).await?;
    let given = events.dispatched::<ConsentChanged>().len();

    forget(&app, &scene.grace).await;
    forget(&app, &scene.grace).await;

    for id in [scene.id, planned, past] {
        assert_eq!(
            participant_column::<String>(id, scene.grace.member(), "role").await?,
            None
        );
        assert_eq!(
            participant_column::<String>(id, scene.ada.member(), "role").await?,
            Some("host".to_owned())
        );
    }
    // The others hear of the meetings that go on, and of what she withdrew, once.
    events.assert_dispatched_times::<ParticipantRemoved>(2);
    assert_eq!(events.dispatched::<ConsentChanged>().len(), given + 2);
    let open: u64 = db::table("meeting_consents")
        .filter(col("withdrawn_at").is_null())
        .count()
        .await?;
    assert_eq!(open, 0);
    Ok(())
}

#[laravel::test(app = create_app_with_a_listener)]
async fn who_is_gone_is_recorded_no_more_though_leaving_fails(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    scene.starts(&app).await?;
    FAILING.lock().unwrap().push(scene.room.clone());

    app.job(ForgetMember::new(scene.grace.member())).await.assert_failed();

    assert_eq!(withdrawn_tracks().await?, 1);
    scene.sync(&app).await;
    assert_eq!(scene.recorded().len(), 0);
    Ok(())
}

#[laravel::test(app = create_app_with_a_listener)]
async fn a_meeting_that_fails_holds_up_no_other_and_is_left_by_the_next_try(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let failing = plain(&scene.ada, &[&scene.grace]).await?;
    let newest = plain(&scene.ada, &[&scene.grace]).await?;
    let room = room_of(failing).await?;
    FAILING.lock().unwrap().push(room.clone());
    let grace = scene.grace.member();

    app.job(ForgetMember::new(grace)).await.assert_failed();

    assert_eq!((role(scene.id, grace).await?, role(newest, grace).await?), (None, None));
    assert_eq!(role(failing, grace).await?.as_deref(), Some("member"));
    FAILING.lock().unwrap().retain(|failing| *failing != room);
    forget(&app, &scene.grace).await;
    assert_eq!(role(failing, grace).await?, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_had_left_before_withdraws_too(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    scene.starts(&app).await?;
    remove(scene.id, &scene.ada, scene.grace.member()).await?;

    forget(&app, &scene.grace).await;

    assert_eq!(withdrawn_tracks().await?, 1);
    assert_eq!(role(scene.id, scene.ada.member()).await?.as_deref(), Some("host"));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_whose_last_host_is_gone_gets_the_first_person_invited(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let (grace, alan) = (User::using("Grace").await?, User::using("Alan").await?);
    let review = NewMeeting::titled(Title::parse("Review")?);
    let review = review.with_members([ASSISTANT, grace.member(), alan.member()]);
    let id = schedule(ada.member(), review).await?.id;

    forget(&app, &ada).await;

    assert_eq!(role(id, ada.member()).await?, None);
    assert_eq!(role(id, grace.member()).await?.as_deref(), Some("host"));
    for other in [ASSISTANT, alan.member()] {
        assert_eq!(role(id, other).await?.as_deref(), Some("member"));
    }
    // An agent hosts only where no person is left; the meeting goes on.
    forget(&app, &grace).await;
    forget(&app, &alan).await;
    assert_eq!(role(id, ASSISTANT).await?.as_deref(), Some("host"));
    let replaced: Vec<(Member, Member)> = events
        .dispatched::<HostReplaced>()
        .iter()
        .map(|replaced| (replaced.before, replaced.after))
        .collect();
    assert_eq!(
        replaced,
        [
            (ada.member(), grace.member()),
            (grace.member(), alan.member()),
            (alan.member(), ASSISTANT),
        ]
    );
    events.assert_not_dispatched::<MeetingEnded>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_with_another_host_gets_no_second_one(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    db::table("meeting_participants")
        .filter(col("member_id").eq(scene.alan.id))
        .update(values! { role: "host" })
        .await?;

    forget(&app, &scene.ada).await;

    assert_eq!(role(scene.id, scene.grace.member()).await?.as_deref(), Some("member"));
    assert_eq!(role(scene.id, scene.alan.member()).await?.as_deref(), Some("host"));
    events.assert_not_dispatched::<HostReplaced>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_that_is_over_ends_no_second_time(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let (ada, grace) = (User::using("Ada").await?, User::using("Grace").await?);
    let past = call(ada.member(), grace.member()).await?.id;
    end(past, &ada).await?;
    let ended = meeting_column::<Timestamp>(past, "ended_at").await?;

    app.travel(10.minutes());
    forget(&app, &grace).await;

    assert_eq!(meeting_column::<Timestamp>(past, "ended_at").await?, ended);
    events.assert_dispatched_times::<MeetingEnded>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_nobody_is_left_in_goes_with_its_guests_unless_it_was_recorded(
    app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let recorded = scene.id;
    scene.starts(&app).await?;
    arrive(recorded, GuestName::parse("Charles")?, &[]).await?;
    let alone = NewMeeting::titled(Title::parse("Alone")?)
        .letting_guests_in()
        .allowing_recording();
    let alone = schedule(scene.ada.member(), alone).await?.id;
    arrive(alone, GuestName::parse("Dora")?, &[ConsentKind::Recording]).await?;

    for user in [&scene.ada, &scene.grace, &scene.alan] {
        forget(&app, user).await;
    }

    let left: Vec<MeetingId> = db::table("meetings").pluck("id").await?;
    assert_eq!(left, [recorded]);
    let guests: Vec<String> = db::table("meeting_guests").pluck("name").await?;
    assert_eq!(guests, ["Charles"]);
    assert_eq!(count("meeting_participants").await?, 0);
    events.assert_dispatched_times::<MeetingEnded>(2);
    events.assert_dispatched_where::<MeetingDeleted>(|deleted| deleted.meeting_id == alone);
    events.assert_dispatched_times::<MeetingDeleted>(1);
    queue.assert_pushed_where::<TellMediaServer>(|told| told.closes() && told.room().as_str() == scene.room);
    scene.sync(&app).await;
    assert_eq!(scene.shown(), None);
    Ok(())
}

/// Runs the daily prunes of recordings, transcripts and meetings, in the order the job that forgets a member chains them.
async fn prune(app: &Application) {
    app.job(PruneRecordings::default()).await.assert_succeeded();
    app.job(PruneTranscripts::default()).await.assert_succeeded();
    app.job(PruneMeetings::default()).await.assert_succeeded();
}

/// A meeting Ada recorded and had written down with Grace, which a guest joined; Alan and Lin take part, too.
async fn recorded(app: &Application) -> laravel::Result<Written> {
    let written = Written::new(app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(app).await.assert_succeeded();
    arrive(
        written.scene.id,
        GuestName::parse("Charles")?,
        &[ConsentKind::Transcript],
    )
    .await?;
    assert_ne!(files(STORE).await?, Vec::<String>::new());
    Ok(written)
}

#[laravel::test(app = web::create_app)]
async fn a_recorded_meeting_nobody_is_left_in_goes_with_its_recordings_and_transcripts_at_the_prunes(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let events = event::fake();
    let queue = queue::fake();
    let written = recorded(&app).await?;
    let (scene, id) = (&written.scene, written.scene.id);

    for user in [&scene.ada, &scene.grace, &scene.alan, &written.lin] {
        forget(&app, user).await;
    }
    queue.assert_chained::<(PruneRecordings, PruneTranscripts, PruneMeetings)>();
    prune(&app).await;

    assert_eq!(count("meetings").await?, 0);
    for table in [
        "meeting_recordings",
        "meeting_recording_tracks",
        "meeting_transcripts",
        "meeting_transcript_lines",
        "meeting_consents",
        "meeting_guests",
    ] {
        assert_eq!(count(table).await?, 0, "{table}");
    }
    assert_eq!(files(STORE).await?, Vec::<String>::new());
    events.assert_dispatched_where::<RecordingDeleted>(|deleted| deleted.meeting_id == id && deleted.by.is_none());
    events.assert_dispatched_where::<TranscriptDeleted>(|deleted| deleted.meeting_id == id && deleted.by.is_none());
    events.assert_dispatched_where::<MeetingDeleted>(|deleted| deleted.meeting_id == id && !deleted.expired);
    Ok(())
}

/// The application where another prune takes every other due meeting as soon as this one deleted its first recording or
/// transcript: after this one read its list, and before it locks the next meeting.
fn create_app_with_another_prune() -> Application {
    web::configure()
        .with_events(|events, _| {
            events.listen(async |event: Event<RecordingDeleted>| take_all_but(event.meeting_id).await);
            events.listen(async |event: Event<TranscriptDeleted>| take_all_but(event.meeting_id).await);
        })
        .create()
}

async fn take_all_but(id: MeetingId) -> laravel::Result<()> {
    db::table("meeting_transcripts")
        .filter(col("meeting_id").ne(id))
        .delete()
        .await?;
    db::table("meeting_recordings")
        .filter(col("meeting_id").ne(id))
        .delete()
        .await?;
    db::table("meetings").filter(col("id").ne(id)).delete().await.map(drop)
}

/// Two meetings with a recording and a transcript that nobody is left in; the first one.
async fn two_abandoned(app: &Application) -> laravel::Result<MeetingId> {
    let (first, second) = (Scene::new().await?, Scene::new().await?);
    for scene in [&first, &second] {
        start_recording(scene.id, &scene.ada, Records::SoundAndTranscript).await?;
        for user in [&scene.grace, &scene.alan, &scene.ada] {
            forget(app, user).await;
        }
        scene.sync(app).await;
    }
    Ok(first.id)
}

#[laravel::test(app = create_app_with_another_prune)]
async fn a_prune_of_recordings_passes_by_a_meeting_another_one_took(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let first = two_abandoned(&app).await?;

    app.job(PruneRecordings::default()).await.assert_succeeded();

    assert_eq!(db::table("meetings").pluck::<MeetingId>("id").await?, [first]);
    assert_eq!(count("meeting_recordings").await?, 0);
    Ok(())
}

#[laravel::test(app = create_app_with_another_prune)]
async fn a_prune_of_transcripts_passes_by_a_meeting_another_one_took(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let first = two_abandoned(&app).await?;

    app.job(PruneTranscripts::default()).await.assert_succeeded();

    assert_eq!(db::table("meetings").pluck::<MeetingId>("id").await?, [first]);
    assert_eq!(count("meeting_transcripts").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recorded_meeting_someone_is_left_in_keeps_everything_at_the_prunes(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let events = event::fake();
    let queue = queue::fake();
    let written = recorded(&app).await?;
    let scene = &written.scene;
    let stored = files(STORE).await?;

    for user in [&scene.ada, &scene.grace, &scene.alan] {
        forget(&app, user).await;
    }
    queue.assert_not_pushed::<PruneRecordings>();
    prune(&app).await;

    assert_eq!(count("meetings").await?, 1);
    assert_eq!(count("meeting_recordings").await?, 1);
    assert_eq!(count("meeting_transcripts").await?, 1);
    assert_eq!(count("meeting_guests").await?, 1);
    assert_eq!(files(STORE).await?, stored);
    events.assert_not_dispatched::<MeetingDeleted>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_meeting_left_open_for_nobody_goes_with_who_created_it_and_those_of_others_stay(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let events = event::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::organizer("Grace").await?;
    let left_open = plain(&ada, &[]).await?;
    let of_grace = plain(&grace, &[]).await?;
    let handed_on = plain(&ada, &[&grace]).await?;
    remove(left_open, &ada, ada.member()).await?;
    remove(of_grace, &grace, grace.member()).await?;

    forget(&app, &ada).await;

    assert_eq!(meeting_column::<i64>(left_open, "id").await?, None);
    events.assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == left_open);
    events.assert_dispatched_where::<MeetingDeleted>(|deleted| deleted.meeting_id == left_open && !deleted.expired);
    for id in [of_grace, handed_on] {
        assert!(meeting_column::<i64>(id, "id").await?.is_some());
        assert_eq!(meeting_column::<Timestamp>(id, "ended_at").await?, None);
    }
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_ends_when_the_one_called_is_gone(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;

    forget(&app, &grace).await;

    events
        .assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == id && ended.recipients == [ada.member()]);
    assert_eq!(
        participant_column::<CallState>(id, ada.member(), "call_state").await?,
        Some(CallState::Accepted)
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_agent_is_forgotten_and_a_person_with_the_same_key_stays(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let agent = Member::Agent(scene.grace.id);
    laravel_rust_meetings::invite(scene.id, &scene.ada, &[agent]).await?;
    scene.consents(Attendee::Member(agent)).await?;
    scene.consents(attending(&scene.grace)).await?;

    app.job(ForgetMember::new(agent)).await.assert_succeeded();

    assert_eq!(participant_column::<String>(scene.id, agent, "role").await?, None);
    assert!(
        participant_column::<String>(scene.id, scene.grace.member(), "role")
            .await?
            .is_some()
    );
    let kept: Vec<String> = db::table("meeting_consents")
        .filter(col("withdrawn_at").is_null())
        .pluck("attendee_kind")
        .await?;
    assert_eq!(kept, ["person"]);
    assert!(asked_about(&scene.room).iter().all(|line| !line.starts_with("remove")));
    Ok(())
}

// A consent given between the withdrawal and the leaving, by a request that was under way when the account went, is
// withdrawn as well: the files of an account that is gone are never kept as consented.
#[laravel::test(app = create_app_with_a_listener)]
async fn a_consent_given_while_the_account_goes_is_withdrawn_too(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = attending(&scene.grace);
    scene.microphone(grace, "grace");
    scene.consents(grace).await?;
    scene.starts(&app).await?;
    AGAIN.lock().unwrap().push(scene.room.clone());

    forget(&app, &scene.grace).await;
    scene.sync(&app).await;

    assert!(AGAIN.lock().unwrap().is_empty(), "the consent was given again");
    assert_eq!(scene.recorded(), Vec::<String>::new());
    let given = db::table("meeting_consents")
        .filter(col("withdrawn_at").is_null())
        .count()
        .await?;
    assert_eq!(given, 0);
    assert_eq!(withdrawn_tracks().await?, 1);
    Ok(())
}

// The job that ends a scheduled meeting at its time finds nothing to end once the meeting went with its last member: it
// ends quietly, and nothing lands among the failed jobs.
#[laravel::test(app = web::create_app)]
async fn the_end_of_a_meeting_that_went_with_its_last_member_passes_quietly(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let starts = Timestamp::now();
    let review = NewMeeting::titled(Title::parse("Review")?).at(starts, Some(starts + 1.hours()));
    let id = schedule(ada.member(), review).await?.id;
    join(id, &ada).await?;
    queue.assert_pushed_where::<EndScheduled>(|job| job.job().meeting_id() == id);

    forget(&app, &ada).await;
    app.travel(3.hours());

    assert_eq!(count("meetings").await?, 0);
    app.job(EndScheduled::of(id)).await.assert_succeeded();
    Ok(())
}
