//! Suspending a member whose account is switched off: they leave every room and get into none, the calls that ring for
//! them end, and everything kept of them is there when they come back.

use std::sync::Mutex;

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::event::{self, Event, listener};
use laravel::queue::{self, QueueFake};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    ACCOUNT_SUSPENDED, Attendee, AttendeeLeft, CallAnswer, ForgetMember, HostReplaced, LeaveRooms, MarkMissed,
    MeetingAccount, MeetingEnded, MeetingId, NewMeeting, NoteMissedCall, Records, SyncRecording, TellMediaServer,
    answer_call, call, calls_of, end, invite, join, reinstate, schedule, start_huddle, start_recording, suspend,
};

use crate::common::{count, group_of, meeting_column, participant_column, room_of};
use crate::scene::{Scene, attending};
use crate::web::{self, ASSISTANT, User, report};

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

/// Suspends `member` as the application does, and runs the job that follows.
async fn switched_off(app: &Application, member: Member) -> laravel::Result<()> {
    suspend(member).await?;
    app.job(LeaveRooms::of(member)).await.assert_succeeded();
    Ok(())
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
async fn who_is_suspended_leaves_the_room_and_keeps_their_place_in_it(app: Application) -> laravel::Result<()> {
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

    switched_off(&app, grace).await?;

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

#[laravel::test(app = web::create_app)]
async fn who_is_suspended_joins_nothing_until_they_are_back(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = review(&ada, &[grace.member()]).await?;
    join(id, &ada).await?;
    let group = group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(group, ada.member()).await?.meeting.id;
    switched_off(&app, grace.member()).await?;

    for meeting in [id, huddle] {
        let refused = join(meeting, &grace).await.unwrap_err();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert_eq!(refused.to_string(), ACCOUNT_SUSPENDED);
    }
    assert_eq!(role(huddle, grace.member()).await?, None);
    join(id, &ada).await?;

    // The token she got before lets her in, and out again.
    let told = told_to_remove(&queue, id, grace.member()).await?;
    comes_in(&app, id, grace.member()).await?;
    assert_eq!(is_present(id, grace.member()).await?, Some(false));
    assert_eq!(told_to_remove(&queue, id, grace.member()).await?, told + 1);

    reinstate(grace.member()).await?;
    join(id, &grace).await?;
    comes_in(&app, id, grace.member()).await?;
    assert_eq!(is_present(id, grace.member()).await?, Some(true));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_that_rings_for_who_is_suspended_is_missed(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let id = call(ada.member(), grace.member()).await?.id;

    switched_off(&app, grace.member()).await?;

    assert_eq!(call_state(id, grace.member()).await?.as_deref(), Some("missed"));
    assert!(has_ended(id).await?);
    // Nobody ended it: the caller doesn't learn why nobody answered.
    events.assert_dispatched_where::<MeetingEnded>(|ended| ended.meeting_id == id && ended.by.is_none());
    assert_eq!(calls_of(grace.member(), None).await?.len(), 1);
    assert_eq!(calls_of(ada.member(), None).await?[0].other, Some(grace.member()));
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_between_two_ends_with_whoever_is_suspended(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let taken = call(ada.member(), grace.member()).await?.id;
    answer_call(taken, grace.member(), CallAnswer::Accept).await?;
    let ringing = call(grace.member(), alan.member()).await?.id;

    switched_off(&app, grace.member()).await?;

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
async fn a_call_of_three_goes_on_without_who_is_suspended(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;

    switched_off(&app, grace.member()).await?;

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
async fn a_call_missed_after_its_caller_was_suspended_is_noted_as_the_callers(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = call(ada.member(), grace.member()).await?.id;
    invite(id, &ada, &[alan.member()]).await?;

    switched_off(&app, ada.member()).await?;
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
async fn who_was_invited_first_hosts_too_once_the_last_host_is_suspended(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let id = review(&ada, &[ASSISTANT, grace.member(), alan.member()]).await?;
    join(id, &ada).await?;

    switched_off(&app, ada.member()).await?;

    events.assert_dispatched_times::<HostReplaced>(1);
    events.assert_dispatched_where::<HostReplaced>(|replaced| {
        replaced.meeting_id == id && replaced.before == ada.member() && replaced.after == grace.member()
    });
    assert_eq!(role(id, ada.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(id, alan.member()).await?.as_deref(), Some("member"));

    // Ada keeps her role and can't host now all the same, so Alan does.
    switched_off(&app, grace.member()).await?;
    assert_eq!(role(id, alan.member()).await?.as_deref(), Some("host"));

    // With Alan hosting, nobody else has to.
    switched_off(&app, ada.member()).await?;
    events.assert_dispatched_times::<HostReplaced>(2);

    // Only the agent is left, who then hosts.
    switched_off(&app, alan.member()).await?;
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

    switched_off(&app, ada.member()).await?;

    assert_eq!(role(id, ada.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(id, grace.member()).await?.as_deref(), Some("host"));
    events.assert_dispatched_times::<HostReplaced>(1);
    queue.assert_not_pushed::<TellMediaServer>();
    join(id, &grace).await?;
    end(id, &grace).await?;
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_account_that_is_deleted_hands_over_to_who_is_not_suspended(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let with_alan = review(&ada, &[grace.member(), alan.member()]).await?;
    let grace_alone = review(&ada, &[grace.member()]).await?;
    switched_off(&app, grace.member()).await?;

    app.job(ForgetMember::new(ada.member())).await.assert_succeeded();

    assert_eq!(role(with_alan, alan.member()).await?.as_deref(), Some("host"));
    assert_eq!(role(with_alan, grace.member()).await?.as_deref(), Some("member"));
    // Nobody else is left to host it, so she does once she is back.
    assert_eq!(role(grace_alone, grace.member()).await?.as_deref(), Some("host"));

    app.job(ForgetMember::new(grace.member())).await.assert_succeeded();
    assert_eq!(count("meeting_suspended_members").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recording_follows_who_is_suspended_out_of_the_room(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let scene = Scene::new().await?;
    start_recording(scene.id, &scene.ada, Records::Sound).await?;
    let before = queue.pushed::<SyncRecording>().len();

    switched_off(&app, scene.grace.member()).await?;

    assert_eq!(queue.pushed::<SyncRecording>().len(), before + 1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_agent_is_suspended_as_a_person_is(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let agent_with_her_key = Member::Agent(grace.id);
    let id = call(ada.member(), agent_with_her_key).await?.id;
    let hers = call(ada.member(), grace.member()).await?.id;

    // An agent and a person with the same key are two members.
    suspend(agent_with_her_key).await?;
    answer_call(hers, grace.member(), CallAnswer::Accept).await?;
    join(hers, &grace).await?;
    switched_off(&app, grace.member()).await?;
    assert!(has_ended(hers).await?);
    assert!(!has_ended(id).await?);

    app.job(LeaveRooms::of(agent_with_her_key)).await.assert_succeeded();
    assert!(has_ended(id).await?);
    assert_eq!(count("meeting_suspended_members").await?, 2);
    assert_eq!(queue.pushed::<LeaveRooms>().len(), 2);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn suspending_again_changes_nothing_more(app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    let grace = scene.grace.member();
    comes_in(&app, scene.id, grace).await?;

    switched_off(&app, grace).await?;
    let left_at = participant_column::<Timestamp>(scene.id, grace, "left_at").await?;
    switched_off(&app, grace).await?;

    assert_eq!(count("meeting_suspended_members").await?, 1);
    assert_eq!(
        participant_column::<Timestamp>(scene.id, grace, "left_at").await?,
        left_at
    );
    events.assert_dispatched_times::<AttendeeLeft>(1);
    Ok(())
}

// The queue was behind, and they are in a new call when the job of their suspension runs.
#[laravel::test(app = web::create_app)]
async fn a_job_that_runs_once_they_are_back_takes_them_out_of_nothing(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    suspend(grace.member()).await?;
    reinstate(grace.member()).await?;
    let id = call(grace.member(), ada.member()).await?.id;
    comes_in(&app, id, grace.member()).await?;

    app.job(LeaveRooms::of(grace.member())).await.assert_succeeded();

    assert!(!has_ended(id).await?);
    assert_eq!(is_present(id, grace.member()).await?, Some(true));
    assert_eq!(told_to_remove(&queue, id, grace.member()).await?, 0);
    queue.assert_pushed_times::<LeaveRooms>(1);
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

    suspend(grace).await?;
    reinstate(grace).await?;
    app.job(LeaveRooms::of(grace)).await.assert_succeeded();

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

    suspend(grace.member()).await?;
    app.job(LeaveRooms::of(grace.member())).await.assert_failed();
    let mut present = Vec::new();
    for id in &ids {
        present.push(is_present(*id, grace.member()).await?);
    }
    assert_eq!(present, [Some(false), Some(true), Some(false)]);

    // The next attempt finishes what the first left.
    FAILING.lock().unwrap().retain(|room| *room != failing);
    app.job(LeaveRooms::of(grace.member())).await.assert_succeeded();
    assert_eq!(is_present(ids[1], grace.member()).await?, Some(false));
    Ok(())
}
