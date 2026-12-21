//! Consents to a recording or a transcript: each attendee gives their own, withdraws it, and the others hear of it.

use laravel::broadcast;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_chat::Title;
use laravel_rust_meetings::{
    Attendee, ConsentChanged, ConsentKind, MeetingAccount, NewMeeting, RECORDING_NOT_ALLOWED, end, give_consent,
    meeting, schedule, withdraw_consent,
};

use crate::common::count;
use crate::web::{self, User, send};

#[laravel::test(app = web::create_app)]
async fn a_consent_is_given_once_withdrawn_and_given_again(_app: Application) -> laravel::Result<()> {
    let broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let grace = User::using("Grace").await?;
    let review = schedule(
        ada.member(),
        NewMeeting::titled(Title::parse("Review")?)
            .with_members([grace.member()])
            .allowing_recording(),
    )
    .await?;
    let grace_attending = Attendee::Member(grace.member());

    give_consent(review.id, grace_attending, ConsentKind::Recording).await?;
    give_consent(review.id, grace_attending, ConsentKind::Recording).await?;
    give_consent(review.id, grace_attending, ConsentKind::Transcript).await?;
    withdraw_consent(review.id, grace_attending, ConsentKind::Transcript).await?;
    withdraw_consent(review.id, grace_attending, ConsentKind::Transcript).await?;

    let consents = meeting(review.id, &ada).await?.consents;
    assert_eq!(consents.len(), 1);
    assert_eq!(consents[0].attendee, grace_attending);
    assert_eq!(consents[0].kind, ConsentKind::Recording);
    assert_eq!(count("meeting_consents").await?, 2);
    broadcasts.assert_broadcasted_times::<ConsentChanged>(3);
    broadcasts.assert_broadcasted_where::<ConsentChanged>(|event| {
        event.payload["kind"] == "transcript" && event.payload["given"] == false && event.channels.len() == 2
    });

    give_consent(review.id, grace_attending, ConsentKind::Transcript).await?;
    let again: Option<Timestamp> = laravel::db::table("meeting_consents")
        .filter(laravel::db::col("kind").eq("transcript"))
        .value("withdrawn_at")
        .await?;
    assert_eq!(again, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn only_who_takes_part_consents_and_not_after_the_end(_app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = laravel::queue::fake();
    let ada = User::organizer("Ada").await?;
    let outsider = User::using("Outsider").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).allowing_recording();
    let review = schedule(ada.member(), review).await?;
    let ada_attending = Attendee::Member(ada.member());
    give_consent(review.id, ada_attending, ConsentKind::Recording).await?;

    let stranger = give_consent(review.id, Attendee::Member(outsider.member()), ConsentKind::Recording)
        .await
        .unwrap_err();
    let unknown_guest = give_consent(
        review.id,
        Attendee::Guest(laravel_rust_meetings::GuestId::new(1)),
        ConsentKind::Recording,
    )
    .await
    .unwrap_err();
    end(review.id, &ada).await?;
    let late = give_consent(review.id, ada_attending, ConsentKind::Transcript)
        .await
        .unwrap_err();
    withdraw_consent(review.id, ada_attending, ConsentKind::Recording).await?;

    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);
    assert_eq!(unknown_guest.status(), StatusCode::NOT_FOUND);
    assert_eq!(late.status(), StatusCode::CONFLICT);
    assert_eq!(
        meeting(review.id, &ada).await?.consents,
        [] as [laravel_rust_meetings::Consent; 0]
    );
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn the_routes_take_the_kind_from_the_path(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let ada = User::organizer("Ada").await?;
    let review = NewMeeting::titled(Title::parse("Review")?).allowing_recording();
    let review = schedule(ada.member(), review).await?;
    let path = |kind: &str| format!("/meetings/{}/consents/{kind}", review.id);

    send(&app, "PUT", &path("recording"), Some(&ada), None)
        .await
        .assert_no_content();
    send(&app, "PUT", &path("photos"), Some(&ada), None)
        .await
        .assert_not_found();
    send(&app, "DELETE", &path("recording"), Some(&ada), None)
        .await
        .assert_no_content();

    assert_eq!(count("meeting_consents").await?, 1);
    assert_eq!(
        meeting(review.id, &ada).await?.consents,
        [] as [laravel_rust_meetings::Consent; 0]
    );
    Ok(())
}

// A meeting scheduled without recording keeps no consent to one, from the routes or the package's API alike; saying no
// is never refused.
#[laravel::test(app = web::create_app)]
async fn a_meeting_without_recording_keeps_no_consent_to_one(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let events = laravel::event::fake();
    let ada = User::organizer("Ada").await?;
    let review = schedule(ada.member(), NewMeeting::titled(Title::parse("Review")?)).await?;
    let path = |kind: &str| format!("/meetings/{}/consents/{kind}", review.id);

    for kind in ["recording", "transcript"] {
        send(&app, "PUT", &path(kind), Some(&ada), None)
            .await
            .assert_forbidden()
            .assert_json_path("message", RECORDING_NOT_ALLOWED);
        send(&app, "DELETE", &path(kind), Some(&ada), None)
            .await
            .assert_no_content();
    }
    let refused = give_consent(review.id, Attendee::Member(ada.member()), ConsentKind::Recording)
        .await
        .unwrap_err();

    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let given = laravel::db::table("meeting_consents")
        .filter(laravel::db::col("given_at").is_not_null())
        .count()
        .await?;
    assert_eq!(given, 0);
    events.assert_not_dispatched_where::<ConsentChanged>(|changed| changed.given);
    Ok(())
}
