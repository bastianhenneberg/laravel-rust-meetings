//! Calls: they ring for the callee, who accepts or declines; a call nobody answers is missed.

use laravel::broadcast;
use laravel::db;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    CALL_TO_ONESELF, CallAnswer, CallAnswered, CallDirection, CallState, MarkMissed, MeetingAccount, MeetingEnded,
    MeetingId, MeetingKind, MissedCallsSeen, NewMeeting, NoteMissedCall, ONLY_HOSTS, RING_SECONDS, TellMediaServer,
    answer_call, call, calls_of, end, hang_up, invite, join, remove, ringing_for, schedule, see_missed_calls,
    start_huddle, unseen_missed_calls,
};

use crate::common::{assert_invalid, count, meeting_column, participant_column};
use crate::web::{self, ASSISTANT, User, send};

#[laravel::test(app = web::create_app)]
async fn a_call_rings_for_the_callee_and_is_marked_missed_after_it_rang(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    let called = call(ada.member(), grace.member()).await?;

    assert_eq!(called.kind, MeetingKind::Call);
    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("ringing".to_owned())
    );
    queue.assert_pushed_where::<MarkMissed>(|job| {
        job.job().meeting_id() == called.id && job.delay() == RING_SECONDS.seconds()
    });
    // The callee's page names who calls without asking: the event says how the application shows them.
    broadcasts.assert_broadcasted_where::<laravel_rust_meetings::MeetingCreated>(|event| {
        event.channels == [format!("private-meetings.members.person.{}", grace.id)]
            && event.payload["by_profile"]["name"] == "Ada"
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn nobody_calls_themselves(_app: Application) -> laravel::Result<()> {
    let ada = User::using("Ada").await?;

    let error = call(ada.member(), ada.member()).await.unwrap_err();

    assert_invalid(&error, "member", CALL_TO_ONESELF);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_call_that_rang_out_is_missed_and_ends(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    app.job(MarkMissed::of(called.id)).await.assert_succeeded();
    app.job(MarkMissed::of(called.id)).await.assert_succeeded();

    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("missed".to_owned())
    );
    assert!(meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some());
    broadcasts.assert_broadcasted_times::<MeetingEnded>(1);
    broadcasts.assert_broadcasted_where::<CallAnswered>(|event| event.payload["state"] == "missed");
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_caller_hangs_up_a_ringing_call_and_it_stops_ringing_for_the_callee(
    app: Application,
) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let stranger = User::using("Alan").await?;
    let called = call(ada.member(), grace.member()).await?;
    let end = format!("/meetings/{}/end", called.id);

    send(&app, "POST", &end, None, None).await.assert_status(401);
    send(&app, "POST", &end, Some(&stranger), None).await.assert_status(404);
    send(&app, "POST", "/meetings/x/end", Some(&ada), None)
        .await
        .assert_status(404);
    send(&app, "POST", &end, Some(&grace), None)
        .await
        .assert_status(403)
        .assert_json_path("message", ONLY_HOSTS);
    assert!(meeting_column::<Timestamp>(called.id, "ended_at").await?.is_none());

    send(&app, "POST", &end, Some(&ada), None).await.assert_no_content();

    assert!(meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some());
    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("missed".to_owned())
    );
    // The callee's page stops ringing on either event.
    let graces_channel = format!("private-meetings.members.person.{}", grace.id);
    broadcasts.assert_broadcasted_where::<CallAnswered>(|event| {
        event.payload["state"] == "missed" && event.channels.contains(&graces_channel)
    });
    broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| event.channels.contains(&graces_channel));
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn accepting_lets_the_callee_in_and_ringing_out_changes_nothing_then(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    answer_call(called.id, grace.member(), CallAnswer::Accept).await?;
    let again = answer_call(called.id, grace.member(), CallAnswer::Decline)
        .await
        .unwrap_err();
    app.job(MarkMissed::of(called.id)).await.assert_succeeded();
    join(called.id, &grace).await?;

    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("accepted".to_owned())
    );
    assert_eq!(meeting_column::<Timestamp>(called.id, "ended_at").await?, None);
    broadcasts.assert_broadcasted_where::<CallAnswered>(|event| {
        event.payload["state"] == "accepted"
            && event.channels
                == [
                    format!("private-meetings.members.person.{}", ada.id),
                    format!("private-meetings.members.person.{}", grace.id),
                ]
    });
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn joining_a_ringing_call_accepts_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    join(called.id, &grace).await?;

    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("accepted".to_owned())
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn declining_ends_the_call_and_keeps_the_callee_out(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    answer_call(called.id, grace.member(), CallAnswer::Decline).await?;
    let joining = join(called.id, &grace).await.unwrap_err();

    assert!(meeting_column::<Timestamp>(called.id, "ended_at").await?.is_some());
    assert_eq!(joining.status(), StatusCode::CONFLICT);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn leaving_a_call_or_being_taken_out_of_it_ends_it_for_the_one_left(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let left = call(ada.member(), grace.member()).await?;
    let taken_out = call(ada.member(), grace.member()).await?;
    let accepted = call(ada.member(), grace.member()).await?;
    answer_call(accepted.id, grace.member(), CallAnswer::Accept).await?;

    for (id, by) in [(left.id, &grace), (taken_out.id, &ada), (accepted.id, &grace)] {
        send(
            &app,
            "DELETE",
            &format!("/meetings/{id}/participants/p:{}", grace.id),
            Some(by),
            None,
        )
        .await
        .assert_no_content();

        assert!(meeting_column::<Timestamp>(id, "ended_at").await?.is_some());
        let callers_channel = format!("private-meetings.members.person.{}", ada.id);
        broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| {
            event.payload["meeting_id"] == id.get() && event.channels == [callers_channel.clone()]
        });
    }
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn either_of_two_hangs_up_an_answered_call_for_both(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let stranger = User::using("Alan").await?;

    for by in [&ada, &grace] {
        let id = call(ada.member(), grace.member()).await?.id;
        answer_call(id, grace.member(), CallAnswer::Accept).await?;
        let path = format!("/meetings/{id}/hang-up");
        send(&app, "POST", &path, None, None).await.assert_status(401);
        send(&app, "POST", &path, Some(&stranger), None)
            .await
            .assert_status(404);
        assert_eq!(meeting_column::<Timestamp>(id, "ended_at").await?, None);

        // Both may press it at once: the second one finds the call over.
        for _ in 0..2 {
            send(&app, "POST", &path, Some(by), None)
                .await
                .assert_ok()
                .assert_json_path("ended", true);
        }

        assert!(meeting_column::<Timestamp>(id, "ended_at").await?.is_some());
        assert_eq!(
            participant_column::<String>(id, grace.member(), "call_state").await?,
            Some("accepted".to_owned())
        );
        broadcasts.assert_broadcasted_where::<MeetingEnded>(|event| {
            event.payload["meeting_id"] == id.get()
                && event.payload["by"]["id"] == by.id
                && [&ada, &grace].iter().all(|user| {
                    event
                        .channels
                        .contains(&format!("private-meetings.members.person.{}", user.id))
                })
        });
    }
    broadcasts.assert_broadcasted_times::<MeetingEnded>(2);
    queue.assert_pushed_times::<TellMediaServer>(2);
    queue.assert_pushed_where::<TellMediaServer>(|job| job.job().closes());
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn hanging_up_ends_neither_a_call_of_three_nor_another_meeting(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let of_three = call(ada.member(), grace.member()).await?.id;
    answer_call(of_three, grace.member(), CallAnswer::Accept).await?;
    invite(of_three, &ada, &[alan.member()]).await?;
    let review = NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]);
    let planned = schedule(ada.member(), review).await?.id;
    let conversation = crate::common::group_of(&ada, &[&grace]).await?;
    let huddle = start_huddle(conversation, ada.member()).await?.meeting.id;
    join(huddle, &grace).await?;

    for id in [of_three, planned, huddle] {
        for by in [&ada, &grace] {
            send(&app, "POST", &format!("/meetings/{id}/hang-up"), Some(by), None)
                .await
                .assert_ok()
                .assert_json_path("ended", false);
        }
        assert_eq!(meeting_column::<Timestamp>(id, "ended_at").await?, None);
        assert!(
            participant_column::<String>(id, grace.member(), "role")
                .await?
                .is_some()
        );
    }
    broadcasts.assert_not_broadcasted::<MeetingEnded>();

    remove(of_three, &ada, alan.member()).await?;
    assert!(hang_up(of_three, grace.member()).await?, "two are left");
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn who_hangs_up_a_call_that_rings_for_them_declines_it(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    assert!(hang_up(called.id, grace.member()).await?);

    assert_eq!(
        participant_column::<String>(called.id, grace.member(), "call_state").await?,
        Some("declined".to_owned())
    );
    assert_eq!(unseen_missed_calls(grace.member()).await?, 0);
    queue.assert_not_pushed::<NoteMissedCall>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_page_that_opens_while_a_call_rings_learns_of_it_until_it_is_answered_or_rang_out(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let first = call(ada.member(), grace.member()).await?;
    let second = call(alan.member(), grace.member()).await?;
    let ringing = async || Ok::<_, laravel::Error>(ringing_for(grace.member()).await?.map(|meeting| meeting.id));

    assert_eq!(ringing().await?, Some(second.id));
    assert_eq!(ringing_for(ada.member()).await?.map(|meeting| meeting.id), None);
    answer_call(second.id, grace.member(), CallAnswer::Decline).await?;
    assert_eq!(ringing().await?, Some(first.id));

    app.travel(RING_SECONDS.seconds());
    assert_eq!(
        ringing().await?,
        None,
        "a call older than its ring time, should its job be late"
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn both_find_their_call_in_the_list_with_who_called_and_how_it_went(_app: Application) -> laravel::Result<()> {
    use CallDirection::{Incoming, Outgoing};
    use CallState::{Accepted, Declined, Missed, Ringing};

    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let alan = User::using("Alan").await?;
    let accepted = call(ada.member(), grace.member()).await?;
    answer_call(accepted.id, grace.member(), CallAnswer::Accept).await?;
    invite(accepted.id, &ada, &[alan.member()]).await?;
    let declined = call(grace.member(), ada.member()).await?;
    answer_call(declined.id, ada.member(), CallAnswer::Decline).await?;
    let missed = call(ada.member(), grace.member()).await?;
    end(missed.id, &ada).await?;
    let ringing = call(ada.member(), grace.member()).await?;
    schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?).with_members([grace.member()]),
    )
    .await?;

    let seen_by = async |user: &User| {
        let calls = calls_of(user.member(), None).await?;
        Ok::<_, laravel::Error>(
            calls
                .into_iter()
                .map(|call| {
                    (
                        call.meeting_id,
                        call.direction,
                        call.other,
                        call.outcome,
                        call.is_unseen,
                    )
                })
                .collect::<Vec<_>>(),
        )
    };

    let (to_grace, to_ada) = (Some(grace.member()), Some(ada.member()));
    assert_eq!(
        seen_by(&ada).await?,
        [
            (ringing.id, Outgoing, to_grace, Some(Ringing), false),
            (missed.id, Outgoing, to_grace, Some(Missed), false),
            (declined.id, Incoming, to_grace, Some(Declined), false),
            (accepted.id, Outgoing, to_grace, Some(Accepted), false),
        ]
    );
    assert_eq!(
        seen_by(&grace).await?,
        [
            (ringing.id, Incoming, to_ada, Some(Ringing), false),
            (missed.id, Incoming, to_ada, Some(Missed), true),
            (declined.id, Outgoing, to_ada, Some(Declined), false),
            (accepted.id, Incoming, to_ada, Some(Accepted), false),
        ]
    );
    assert_eq!(seen_by(&alan).await?, [], "invited into a call that ran");
    assert_eq!(calls_of(grace.member(), Some(missed.id)).await?.len(), 2);
    assert_eq!(calls_of(ada.member(), None).await?[0].called_at, ringing.created_at);

    remove(ringing.id, &grace, grace.member()).await?;
    assert_eq!(
        seen_by(&ada).await?[0],
        (ringing.id, Outgoing, None, None, false),
        "who left the call is no longer named"
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_missed_call_counts_as_new_until_the_one_called_saw_it(app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let missed = call(ada.member(), grace.member()).await?;
    end(missed.id, &ada).await?;
    let declined = call(ada.member(), grace.member()).await?;
    answer_call(declined.id, grace.member(), CallAnswer::Decline).await?;
    let ringing = call(ada.member(), grace.member()).await?;

    assert_eq!(unseen_missed_calls(grace.member()).await?, 1);
    assert_eq!(unseen_missed_calls(ada.member()).await?, 0);
    see_missed_calls(ada.member()).await?;
    assert_eq!(unseen_missed_calls(grace.member()).await?, 1, "another one saw theirs");
    broadcasts.assert_not_broadcasted::<MissedCallsSeen>();

    send(&app, "POST", "/meetings/calls/seen", Some(&grace), None)
        .await
        .assert_no_content();
    assert_eq!(unseen_missed_calls(grace.member()).await?, 0);
    let own_channel = format!("private-meetings.members.person.{}", grace.id);
    broadcasts.assert_broadcasted_where::<MissedCallsSeen>(|event| event.channels == [own_channel.clone()]);

    app.job(MarkMissed::of(ringing.id)).await.assert_succeeded();
    assert_eq!(
        unseen_missed_calls(grace.member()).await?,
        1,
        "it rang when Grace looked at the list, and was missed only then"
    );
    Ok(())
}

/// Checks that `queue` holds the job that notes the call `id` of Ada's, which Grace missed, and runs it twice.
async fn notes_the_missed_call(app: &Application, queue: &queue::QueueFake, id: MeetingId, ada: &User, grace: &User) {
    queue.assert_pushed_times::<NoteMissedCall>(1);
    queue.assert_pushed_where::<NoteMissedCall>(|job| {
        let job = job.job();
        (job.meeting_id(), job.caller(), job.missed_by()) == (id, ada.member(), grace.member())
    });
    for _ in 0..2 {
        app.job(NoteMissedCall::of(id, ada.member(), grace.member()))
            .await
            .assert_succeeded();
    }
}

#[laravel::test(app = web::create_app)]
async fn a_missed_call_stands_once_in_the_chat_of_the_two(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;

    app.job(MarkMissed::of(called.id)).await.assert_succeeded();
    // The call ends without the chat: only the job writes there.
    assert_eq!(count("chat_messages").await?, 0);
    notes_the_missed_call(&app, &queue, called.id, &ada, &grace).await;

    assert_eq!(count("chat_messages").await?, 1);
    let by_ada = db::table("chat_messages")
        .filter(db::col("kind").eq("call"))
        .filter(db::col("call_id").eq(called.id))
        .filter(db::col("caller_id").eq(ada.id));
    assert_eq!(by_ada.count().await?, 1);
    // The line stands at the time it rang, not when the job ran.
    assert_eq!(
        db::table("chat_messages").value::<Timestamp>("called_at").await?,
        participant_column::<Timestamp>(called.id, grace.member(), "invited_at").await?
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn an_answered_call_and_one_with_an_agent_leave_no_line_in_the_chat(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;

    for answer in [CallAnswer::Decline, CallAnswer::Accept] {
        let called = call(ada.member(), grace.member()).await?;
        answer_call(called.id, grace.member(), answer).await?;
        app.job(MarkMissed::of(called.id)).await.assert_succeeded();
    }
    let to_the_agent = call(ada.member(), ASSISTANT).await?;
    app.job(MarkMissed::of(to_the_agent.id)).await.assert_succeeded();

    assert_eq!(
        participant_column::<String>(to_the_agent.id, ASSISTANT, "call_state").await?,
        Some("missed".to_owned())
    );
    queue.assert_not_pushed::<NoteMissedCall>();
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_missed_call_is_noted_for_nobody_whose_account_went_since(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    let called = call(ada.member(), grace.member()).await?;
    app.job(MarkMissed::of(called.id)).await.assert_succeeded();

    app.job(laravel_rust_meetings::ForgetMember::new(ada.member()))
        .await
        .assert_succeeded();
    notes_the_missed_call(&app, &queue, called.id, &ada, &grace).await;

    assert_eq!(count("chat_conversations").await?, 0);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_missed_call_with_someone_the_chat_forgot_is_done_without_a_line(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let queue = queue::fake();
    let ada = User::using("Ada").await?;
    let grace = User::using("Grace").await?;
    laravel_rust_chat::open_direct(ada.member(), grace.member()).await?;
    let called = call(ada.member(), grace.member()).await?;
    app.job(MarkMissed::of(called.id)).await.assert_succeeded();

    laravel_rust_chat::forget_member(ada.member()).await?;
    notes_the_missed_call(&app, &queue, called.id, &ada, &grace).await;

    assert_eq!(count("chat_messages").await?, 0);
    Ok(())
}
