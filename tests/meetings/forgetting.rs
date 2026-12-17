//! Forgetting a member whose account is gone: they are recorded no more, whatever they consented to, and leave every
//! meeting.

use laravel::broadcast;
use laravel::db::{self, col};
use laravel::event;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel_rust_chat::{Member, Title};
use laravel_rust_meetings::{
    Attendee, CallState, ConsentChanged, ConsentKind, ForgetMember, GuestName, MeetingAccount, MeetingEnded, MeetingId,
    NewMeeting, ParticipantRemoved, SyncRecording, TellMediaServer, arrive, call, end, schedule, stop_recording,
};

use crate::common::{count, participant_column};
use crate::scene::{Scene, attending, states, withdrawn_tracks};
use crate::web::{self, User, asked_about};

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
    let planned = plain(&scene.ada, &[&scene.grace]).await?;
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

#[laravel::test(app = web::create_app)]
async fn a_meeting_whose_last_host_is_gone_gets_another(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;

    forget(&app, &scene.ada).await;

    let role = async |user: &User| participant_column::<String>(scene.id, user.member(), "role").await;
    assert_eq!(role(&scene.ada).await?, None);
    assert_eq!(role(&scene.grace).await?.as_deref(), Some("host"));
    assert_eq!(role(&scene.alan).await?.as_deref(), Some("member"));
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
    let alone = NewMeeting::titled(Title::parse("Alone")?).letting_guests_in();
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
    queue.assert_pushed_where::<TellMediaServer>(|told| told.closes() && told.room().as_str() == scene.room);
    scene.sync(&app).await;
    assert_eq!(scene.shown(), None);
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
