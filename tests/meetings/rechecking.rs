//! Asking the application again who may be in meetings: whoever may no more leaves every room and gets into none, the
//! calls that ring for them end, a meeting nobody may be in any more ends, and everything kept of them is there when
//! they come back.

use std::sync::Mutex;

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::event::{self, Event, listener};
use laravel::queue::{self, QueueFake};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    Attendee, AttendeeLeft, CallAnswer, ForgetMember, GuestName, HostReplaced, MarkMissed, MeetingAccount,
    MeetingEnded, MeetingId, MeetingsServiceProvider, NewMeeting, NoteMissedCall, RecheckRooms, Records,
    TellMediaServer, admit, answer_call, arrive, call, calls_of, end, invite, join, schedule, start_huddle,
    start_recording,
};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::measuring::{recording, taken};
use crate::scene::{Scene, attending};
use crate::web::{self, ASSISTANT, FakeMedia, User, bar, let_back_in, report, send};

/// The rooms of the meetings where the application's listener fails once an attendee left.
static FAILING: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[listener(at_dispatch)]
pub async fn fails_where_left(event: Event<AttendeeLeft>) -> laravel::Result<()> {
    let room = room_of(event.meeting_id).await?;
    if FAILING.lock().unwrap().contains(&room) {
        return Err(laravel::Error::msg("the application's listener fails"));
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

/// Takes from `member` the right to use meetings, as the application does, and runs the job it dispatches then.
async fn loses_the_right(app: &Application, member: Member) -> laravel::Result<()> {
    bar(member).await?;
    app.job(RecheckRooms::of(member)).await.assert_succeeded();
    Ok(())
}

fn create_app_with_a_queue() -> Application {
    web::configure().with_env("QUEUE_CONNECTION", "database").create()
}

fn create_app_without_a_directory() -> Application {
    web::configure_meetings(MeetingsServiceProvider::on(FakeMedia { records: false }))
        .refresh_database()
        .create()
}

async fn review(by: &User, others: &[Member]) -> laravel::Result<MeetingId> {
    let meeting = NewMeeting::titled(Title::parse("Review")?).with_members(others.iter().copied());
    Ok(schedule(by.member(), meeting).await?.id)
}

async fn comes_in(app: &Application, id: MeetingId, member: Member) -> laravel::Result<()> {
    let room = room_of(id).await?;
    report(app, &format!("joined {room} {member}"))
        .await
        .assert_no_content();
    Ok(())
}

async fn is_present(id: MeetingId, member: Member) -> laravel::Result<Option<bool>> {
    participant_column(id, member, "is_present").await
}

async fn role(id: MeetingId, member: Member) -> laravel::Result<Option<String>> {
    participant_column(id, member, "role").await
}

async fn call_state(id: MeetingId, member: Member) -> laravel::Result<Option<String>> {
    participant_column(id, member, "call_state").await
}

async fn has_ended(id: MeetingId) -> laravel::Result<bool> {
    Ok(meeting_column::<Timestamp>(id, "ended_at").await?.is_some())
}

/// How often the media server was told to take `member` out of the room of the meeting `id`.
async fn told_to_remove(queue: &QueueFake, id: MeetingId, member: Member) -> laravel::Result<usize> {
    let room = room_of(id).await?;
    Ok(queue
        .pushed::<TellMediaServer>()
        .iter()
        .filter(|told| told.room().as_str() == room && told.removes() == Some(Attendee::Member(member)))
        .count())
}

#[laravel::test(app = web::create_app)]
async fn who_may_no_more_leaves_the_room_and_keeps_their_place_in_it(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let (grace, alan) = (scene.grace.member(), scene.alan.member());
    scene.consents(attending(&scene.grace)).await?;
    let planned = review(&scene.ada, &[grace]).await?;
    let without_her = review(&scene.ada, &[alan]).await?;
    join(without_her, &scene.ada).await?;
    for member in [scene.ada.member(), grace, alan] {
        comes_in(&app, scene.id, member).await?;
    }

    loses_the_right(&app, grace).await?;

    assert_eq!(is_present(scene.id, grace).await?, Some(false));
    assert!(
        participant_column::<Timestamp>(scene.id, grace, "left_at")
            .await?
            .is_some()
    );
    assert_eq!(told_to_remove(&queue, scene.id, grace).await?, 1);
    events.assert_dispatched_times::<AttendeeLeft>(1);
    events.assert_not_dispatched::<HostReplaced>();
    // Everything of hers stays, and the meeting goes on.
    assert_eq!(role(scene.id, grace).await?.as_deref(), Some("member"));
    let consents = db::table("meeting_consents").filter(col("withdrawn_at").is_null());
    assert_eq!(consents.count().await?, 1);
    assert!(!has_ended(scene.id).await?);
    assert_eq!(is_present(scene.id, alan).await?, Some(true));
    // One that hasn't begun, and one she has no place in, hear nothing.
    assert_eq!(role(planned, grace).await?.as_deref(), Some("member"));
    assert_eq!(queue.pushed::<TellMediaServer>().len(), 1);
    Ok(())
}

// The media server's report that they came in can get lost, and they would stay in the room.
#[laravel::test(app = web::create_app)]
async fn who_was_never_reported_in_the_room_is_taken_out_of_it_too(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = scene.grace.member();
    join(scene.id, &scene.grace).await?;

    loses_the_right(&app, grace).await?;

    assert_eq!(told_to_remove(&queue, scene.id, grace).await?, 1);
    assert_eq!(participant_column::<Timestamp>(scene.id, grace, "left_at").await?, None);
    events.assert_not_dispatched::<AttendeeLeft>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_may_no_more_gets_into_no_room_until_they_may_again(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = review(&ada, &[grace.member()]).await?;
    join(id, &ada).await?;
    let group = group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(group, ada.member()).await?.meeting.id;
    loses_the_right(&app, grace.member()).await?;

    for meeting in [id, huddle] {
        let path = format!("/meetings/{meeting}/token");
        send(&app, "POST", &path, Some(&grace), None).await.assert_forbidden();
    }
    assert_eq!(role(huddle, grace.member()).await?, None);

    // The token she got before lets her in, and out again.
    let told = told_to_remove(&queue, id, grace.member()).await?;
    comes_in(&app, id, grace.member()).await?;
    assert_eq!(is_present(id, grace.member()).await?, Some(false));
    assert_eq!(told_to_remove(&queue, id, grace.member()).await?, told + 1);

    let_back_in(grace.member()).await?;
    let path = format!("/meetings/{id}/token");
    send(&app, "POST", &path, Some(&grace), None).await.assert_ok();
    comes_in(&app, id, grace.member()).await?;
    assert_eq!(is_present(id, grace.member()).await?, Some(true));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_that_rings_for_who_may_no_more_is_missed(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;

    loses_the_right(&app, grace.member()).await?;

    assert_eq!(call_state(id, grace.member()).await?.as_deref(), Some("missed"));
    assert!(has_ended(id).await?);
    // Nobody ended it: the caller doesn't learn why nobody answered.
    events.assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == id && ended.by.is_none());
    assert_eq!(calls_of(grace.member(), None).await?.len(), 1);
    assert_eq!(calls_of(ada.member(), None).await?[0].other, Some(grace.member()));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_between_two_ends_once_one_of_them_may_no_more(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let taken = call(ada.member(), grace.member()).await?.id;
    answer_call(taken, grace.member(), CallAnswer::Accept).await?;
    let ringing = call(grace.member(), alan.member()).await?.id;

    loses_the_right(&app, grace.member()).await?;

    for id in [taken, ringing] {
        assert!(has_ended(id).await?);
        events.assert_dispatched_where::<MeetingEnded>(|ended| {
            ended.meeting_id == id && ended.by == Some(grace.member())
        });
    }
    assert_eq!(call_state(taken, grace.member()).await?.as_deref(), Some("accepted"));
    assert_eq!(call_state(ringing, alan.member()).await?.as_deref(), Some("missed"));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_of_three_goes_on_without_who_may_no_more(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;

    loses_the_right(&app, grace.member()).await?;

    assert_eq!(call_state(id, grace.member()).await?.as_deref(), Some("missed"));
    assert!(!has_ended(id).await?);
    let noted = queue.pushed::<NoteMissedCall>();
    assert_eq!(noted.len(), 1);
    assert_eq!(
        (noted[0].caller(), noted[0].missed_by()),
        (ada.member(), grace.member())
    );
    Ok(())
}

// Grace hosts the call she is still called to, as Ada is out: the call she misses is Ada's all the same.
#[laravel::test(app = web::create_app)]
async fn a_call_missed_after_its_caller_left_is_noted_as_the_callers(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;

    loses_the_right(&app, ada.member()).await?;
    app.job(MarkMissed::of(id)).await.assert_succeeded();

    assert_eq!(role(id, grace.member()).await?.as_deref(), Some("host"));
    let noted = queue.pushed::<NoteMissedCall>();
    assert_eq!(noted.len(), 1);
    assert_eq!(
        (noted[0].caller(), noted[0].missed_by()),
        (ada.member(), grace.member())
    );
    Ok(())
}

// Ada's account is deleted, so Grace, whom the call still rings for, is the only one hosting it.
#[laravel::test(app = web::create_app)]
async fn nobody_is_told_of_a_missed_call_from_themselves(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;
    app.job(ForgetMember::new(ada.member())).await.assert_succeeded();
    assert_eq!(role(id, grace.member()).await?.as_deref(), Some("host"));

    app.job(MarkMissed::of(id)).await.assert_succeeded();

    assert_eq!(call_state(id, grace.member()).await?.as_deref(), Some("missed"));
    let noted = queue.pushed::<NoteMissedCall>();
    assert!(noted.iter().all(|note| note.caller() != note.missed_by()));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_was_invited_first_hosts_too_once_the_last_host_may_no_more(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    // The application's directory finds Alan first: when they were invited counts, not its order.
    let alan = User::using("Alan").await?;
    let grace = User::using("Grace").await?;
    let id = review(&ada, &[ASSISTANT, grace.member(), alan.member()]).await?;
    join(id, &ada).await?;

    loses_the_right(&app, ada.member()).await?;

    events.assert_dispatched_times::<HostReplaced>(1);
    events.assert_dispatched_where::<HostReplaced>(|replaced| {
        replaced.meeting_id == id && replaced.before == ada.member() && replaced.after == grace.member()
    });
    assert_eq!(role(id, ada.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(id, alan.member()).await?.as_deref(), Some("member"));

    // Ada keeps her role and can't host now all the same, so Alan does.
    loses_the_right(&app, grace.member()).await?;
    assert_eq!(role(id, alan.member()).await?.as_deref(), Some("host"));

    // With Alan hosting, nobody else has to.
    loses_the_right(&app, ada.member()).await?;
    events.assert_dispatched_times::<HostReplaced>(2);

    // Only the agent is left, who then hosts.
    loses_the_right(&app, alan.member()).await?;
    assert_eq!(role(id, ASSISTANT).await?.as_deref(), Some("host"));
    Ok(())
}

// Its host is away before anyone is there: whoever comes can still let guests in, and end it.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_has_not_begun_gets_another_host_too(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = review(&ada, &[ASSISTANT, grace.member()]).await?;

    loses_the_right(&app, ada.member()).await?;

    assert_eq!(role(id, ada.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(id, grace.member()).await?.as_deref(), Some("host"));
    events.assert_dispatched_times::<HostReplaced>(1);
    queue.assert_not_pushed::<TellMediaServer>();
    join(id, &grace).await?;
    end(id, &grace).await?;
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_account_that_is_deleted_hands_over_to_who_may_be_in_meetings(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let with_alan = review(&ada, &[grace.member(), alan.member()]).await?;
    let grace_alone = review(&ada, &[grace.member()]).await?;
    loses_the_right(&app, grace.member()).await?;

    app.job(ForgetMember::new(ada.member())).await.assert_succeeded();

    assert_eq!(role(with_alan, alan.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(with_alan, grace.member()).await?.as_deref(), Some("member"));
    // Nobody else is left to host it, so she does once she is back.
    assert_eq!(role(grace_alone, grace.member()).await?.as_deref(), Some("host"));

    Ok(())
}

// Nobody who takes part may be in it any more, so it ends as it does for the job that asks again.
#[laravel::test(app = web::create_app)]
async fn a_meeting_that_runs_ends_with_the_account_of_the_last_who_may_be_in_it(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    loses_the_right(&app, scene.grace.member()).await?;
    loses_the_right(&app, scene.alan.member()).await?;
    assert!(!has_ended(scene.id).await?);

    app.job(ForgetMember::new(scene.ada.member())).await.assert_succeeded();

    assert!(has_ended(scene.id).await?);
    assert_eq!(count("meeting_participants").await?, 2);
    Ok(())
}

/// The names of the jobs that wait on the database queue, in the order the worker takes them.
async fn waiting_jobs() -> laravel::Result<Vec<String>> {
    let payloads: Vec<String> = db::table("jobs").order_by("id").pluck("payload").await?;
    Ok(payloads
        .iter()
        .map(|payload| {
            let payload: serde_json::Value = serde_json::from_str(payload).unwrap();
            payload["job"].as_str().unwrap().to_owned()
        })
        .collect())
}

#[laravel::test(app = create_app_with_a_queue)]
async fn a_recording_follows_once_everyone_who_may_no_more_is_out_of_the_room(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let scene = Scene::new().await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    bar(scene.grace.member()).await?;
    bar(scene.alan.member()).await?;
    db::table("jobs").delete().await?;

    app.job(RecheckRooms::everyone()).await.assert_succeeded();

    assert_eq!(
        waiting_jobs().await?,
        [
            "meetings.tell_media_server",
            "meetings.tell_media_server",
            "meetings.sync_recording"
        ]
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_agent_leaves_as_a_person_does(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let agent_with_her_key = Member::Agent(grace.id);
    let id = call(ada.member(), agent_with_her_key).await?.id;
    let hers = call(ada.member(), grace.member()).await?.id;

    // An agent and a person with the same key are two members.
    bar(agent_with_her_key).await?;
    answer_call(hers, grace.member(), CallAnswer::Accept).await?;
    join(hers, &grace).await?;
    loses_the_right(&app, grace.member()).await?;
    assert!(has_ended(hers).await?);
    assert!(!has_ended(id).await?);

    app.job(RecheckRooms::of(agent_with_her_key)).await.assert_succeeded();
    assert!(has_ended(id).await?);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn asking_again_changes_nothing_more(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = scene.grace.member();
    comes_in(&app, scene.id, grace).await?;

    loses_the_right(&app, grace).await?;
    let left_at = participant_column::<Timestamp>(scene.id, grace, "left_at").await?;
    loses_the_right(&app, grace).await?;

    assert_eq!(
        participant_column::<Timestamp>(scene.id, grace, "left_at").await?,
        left_at
    );
    events.assert_dispatched_times::<AttendeeLeft>(1);
    Ok(())
}

// The queue was behind, and they are in a new call when the job runs.
#[laravel::test(app = web::create_app)]
async fn a_job_that_runs_once_they_are_back_takes_them_out_of_nothing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    bar(grace.member()).await?;
    let_back_in(grace.member()).await?;
    let id = call(grace.member(), ada.member()).await?.id;
    comes_in(&app, id, grace.member()).await?;

    app.job(RecheckRooms::of(grace.member())).await.assert_succeeded();

    assert!(!has_ended(id).await?);
    assert_eq!(is_present(id, grace.member()).await?, Some(true));
    assert_eq!(told_to_remove(&queue, id, grace.member()).await?, 0);
    Ok(())
}

// A known limit, as the README says: the job can't tell the room they never left from one they came back to.
#[laravel::test(app = web::create_app)]
async fn who_is_back_before_the_job_ran_stays_in_the_room_they_were_in(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = scene.grace.member();
    comes_in(&app, scene.id, grace).await?;

    bar(grace).await?;
    let_back_in(grace).await?;
    app.job(RecheckRooms::of(grace)).await.assert_succeeded();

    assert_eq!(is_present(scene.id, grace).await?, Some(true));
    assert_eq!(told_to_remove(&queue, scene.id, grace).await?, 0);
    Ok(())
}

#[laravel::test(app = create_app_with_a_listener)]
async fn a_meeting_that_fails_keeps_them_in_no_other(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let mut ids = Vec::new();
    for _ in 0..3 {
        let id = review(&ada, &[grace.member()]).await?;
        join(id, &ada).await?;
        comes_in(&app, id, grace.member()).await?;
        ids.push(id);
    }
    let failing = room_of(ids[1]).await?;
    FAILING.lock().unwrap().push(failing.clone());

    bar(grace.member()).await?;
    app.job(RecheckRooms::of(grace.member())).await.assert_failed();
    let mut present = Vec::new();
    for id in &ids {
        present.push(is_present(*id, grace.member()).await?);
    }
    assert_eq!(present, [Some(false), Some(true), Some(false)]);

    // The next attempt finishes what the first left.
    FAILING.lock().unwrap().retain(|room| *room != failing);
    app.job(RecheckRooms::of(grace.member())).await.assert_succeeded();
    assert_eq!(is_present(ids[1], grace.member()).await?, Some(false));
    Ok(())
}

/// How many statements `job` takes, without the transactions'.
async fn statements_of(app: &Application, job: RecheckRooms) -> usize {
    let statements = recording();
    app.job(job).await.assert_succeeded();
    taken(&statements)
}

// A role lost the right: everyone who has it leaves, wherever they are, and nobody else.
#[laravel::test(app = web::create_app)]
async fn everyone_who_may_no_more_leaves_every_room(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let first = review(&ada, &[grace.member(), alan.member()]).await?;
    let second = review(&ada, &[grace.member()]).await?;
    let without_them = review(&ada, &[ASSISTANT]).await?;
    for id in [first, second, without_them] {
        join(id, &ada).await?;
        comes_in(&app, id, ada.member()).await?;
    }
    comes_in(&app, first, alan.member()).await?;
    comes_in(&app, second, grace.member()).await?;
    bar(grace.member()).await?;
    bar(alan.member()).await?;

    app.job(RecheckRooms::everyone()).await.assert_succeeded();

    assert_eq!(is_present(first, alan.member()).await?, Some(false));
    assert_eq!(is_present(second, grace.member()).await?, Some(false));
    for (id, member) in [
        (first, grace.member()),
        (first, alan.member()),
        (second, grace.member()),
    ] {
        assert_eq!(told_to_remove(&queue, id, member).await?, 1);
    }
    for id in [first, second, without_them] {
        assert_eq!(is_present(id, ada.member()).await?, Some(true));
        assert!(!has_ended(id).await?);
        assert_eq!(told_to_remove(&queue, id, ada.member()).await?, 0);
    }
    Ok(())
}

// The application switches meetings off: every room closes, for the guests as well, and nothing is lost.
#[laravel::test(app = web::create_app)]
async fn every_meeting_that_runs_ends_once_nobody_may_be_in_one(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    let (ada, grace, alan) = (&scene.ada, &scene.grace, &scene.alan);
    let guest = arrive(scene.id, GuestName::parse("Charles")?, &[]).await?.id;
    admit(scene.id, ada, guest).await?;
    let room = room_of(scene.id).await?;
    report(&app, &format!("joined {room} g:{}", guest.get()))
        .await
        .assert_no_content();
    let huddle = start_huddle(group_of(ada, &[grace]).await?, ada.member())
        .await?
        .meeting
        .id;
    let taken_call = call(ada.member(), alan.member()).await?.id;
    answer_call(taken_call, alan.member(), CallAnswer::Accept).await?;
    let ringing = call(grace.member(), alan.member()).await?.id;
    let planned = review(ada, &[grace.member()]).await?;
    let participants = count("meeting_participants").await?;
    let everyone = [ada.member(), grace.member(), alan.member()];
    for member in everyone {
        bar(member).await?;
    }

    app.job(RecheckRooms::everyone()).await.assert_succeeded();

    for id in [scene.id, huddle, taken_call, ringing] {
        assert!(has_ended(id).await?);
        // Nobody of them ended it.
        events.assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == id && ended.by.is_none());
        let room = room_of(id).await?;
        queue.assert_pushed_where::<TellMediaServer>(|told| told.room().as_str() == room && told.removes().is_none());
    }
    assert_eq!(call_state(ringing, alan.member()).await?.as_deref(), Some("missed"));
    assert!(!has_ended(planned).await?);
    assert_eq!(role(planned, ada.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(planned, grace.member()).await?.as_deref(), Some("member"));
    events.assert_not_dispatched::<HostReplaced>();
    assert_eq!(count("meeting_participants").await?, participants);
    assert_eq!(count("meeting_guests").await?, 1);

    // Switched on again, the meeting that was planned begins as if nothing had been.
    for member in everyone {
        let_back_in(member).await?;
    }
    join(planned, ada).await?;
    comes_in(&app, planned, ada.member()).await?;
    assert_eq!(is_present(planned, ada.member()).await?, Some(true));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_of_three_ends_once_only_one_of_them_may_be_in_it(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;
    bar(grace.member()).await?;
    bar(alan.member()).await?;

    app.job(RecheckRooms::everyone()).await.assert_succeeded();

    assert!(has_ended(id).await?);
    events.assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == id && ended.by.is_none());
    Ok(())
}

// The change may be about a role of a thousand people: only the meetings they are in count.
#[laravel::test(app = web::create_app)]
async fn asking_for_everyone_takes_the_same_statements_for_many_people(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = review(&ada, &[grace.member()]).await?;
    join(id, &ada).await?;
    let for_two = statements_of(&app, RecheckRooms::everyone()).await;
    for n in 0..20 {
        let more = User::using(&format!("Member {n}")).await?;
        invite(id, &ada, &[more.member()]).await?;
    }

    assert_eq!(statements_of(&app, RecheckRooms::everyone()).await, for_two);

    // Without a meeting that is open, nobody has to be asked about.
    end(id, &ada).await?;
    assert_eq!(statements_of(&app, RecheckRooms::everyone()).await, 1);
    Ok(())
}

/// How many statements it takes to have `people` leave a meeting that runs, with the jobs for the media server among
/// them: people who are in its room, or were only invited.
async fn statements_to_have_leave(app: &Application, people: usize, in_the_room: bool) -> laravel::Result<usize> {
    let ada = User::organizer("Ada").await?;
    let mut members = Vec::new();
    for n in 0..people {
        members.push(User::using(&format!("Member {n}")).await?.member());
    }
    let id = review(&ada, &members).await?;
    join(id, &ada).await?;
    for member in &members {
        if in_the_room {
            comes_in(app, id, *member).await?;
        }
        bar(*member).await?;
    }
    let statements = statements_of(app, RecheckRooms::everyone()).await;
    end(id, &ada).await?;
    Ok(statements)
}

// Everyone who was invited may have the role that loses the right, and few of them are in the room.
#[laravel::test(app = create_app_with_a_queue)]
async fn only_who_is_in_the_room_costs_a_statement_of_their_own(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();

    let invited = statements_to_have_leave(&app, 2, false).await?;

    assert_eq!(statements_to_have_leave(&app, 40, false).await?, invited);
    assert_eq!(statements_to_have_leave(&app, 2, true).await?, invited + 2);
    assert_eq!(statements_to_have_leave(&app, 40, true).await?, invited + 40);
    Ok(())
}

#[laravel::test(app = create_app_without_a_directory)]
async fn without_a_directory_everyone_may_be_in_meetings(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let huddle = start_huddle(group_of(&ada, &[&grace]).await?, ada.member())
        .await?
        .meeting
        .id;
    comes_in(&app, huddle, ada.member()).await?;
    bar(ada.member()).await?;

    app.job(RecheckRooms::everyone()).await.assert_succeeded();

    assert_eq!(is_present(huddle, ada.member()).await?, Some(true));
    assert!(!has_ended(huddle).await?);
    Ok(())
}
