//! Withdrawals and deletions done again after an older backup came back: once, and never to what came after the log.

use laravel::broadcast;
use laravel::db;
use laravel::event;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_meetings::{
    ConsentAnswer, ConsentChanged, ConsentKind, Erased, Erasure, RecordingDeleted, RecordingId, TranscriptDeleted,
    erase_again, give_consent, withdraw_consent,
};

use crate::common::count;
use crate::scene::{Scene, attending};
use crate::transcripts::{ADA_SAYS, GRACE_SAYS, Written};
use crate::web::{self, Heard};

async fn written(app: &Application) -> laravel::Result<Written> {
    let written = Written::new(app, Heard::Says(ADA_SAYS.to_vec()), Heard::Says(GRACE_SAYS.to_vec())).await?;
    written.transcribes(app).await.assert_succeeded();
    Ok(written)
}

/// Now, as the app's clock says after travelling.
fn now() -> Timestamp {
    laravel::now().timestamp()
}

async fn recording() -> laravel::Result<RecordingId> {
    Ok(RecordingId::new(
        db::table("meeting_recordings").value("id").await?.unwrap_or_default(),
    ))
}

#[laravel::test(app = web::create_app)]
async fn a_withdrawal_the_backup_missed_is_done_again_once(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = written(&app).await?;
    let events = event::fake();
    app.travel(1.hours());
    let grace = attending(&written.scene.grace);
    let erasure = Erasure::ConsentWithdrawn {
        meeting: written.scene.id,
        attendee: grace,
        kind: ConsentKind::Transcript,
    };

    assert_eq!(erase_again(erasure, now()).await?, Erased::Again);
    assert_eq!(erase_again(erasure, now()).await?, Erased::Already);

    assert_eq!(count("meeting_transcript_lines").await?, 2);
    events.assert_dispatched_where::<ConsentChanged>(|changed| {
        changed.attendee == grace && changed.answer == ConsentAnswer::Withdrawn && changed.by.is_none()
    });
    events.assert_dispatched_times::<ConsentChanged>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_consent_given_after_the_log_or_in_a_meeting_with_its_key_again_stays(
    app: Application,
) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = written(&app).await?;
    let id = written.scene.id;
    let grace = attending(&written.scene.grace);
    let erasure = Erasure::ConsentWithdrawn {
        meeting: id,
        attendee: grace,
        kind: ConsentKind::Transcript,
    };
    let before_the_meeting = now() - 1.hours();
    assert_eq!(erase_again(erasure, before_the_meeting).await?, Erased::Newer);

    app.travel(1.hours());
    let logged = now();
    app.travel(1.hours());
    withdraw_consent(id, grace, ConsentKind::Transcript).await?;
    give_consent(id, grace, ConsentKind::Transcript).await?;

    assert_eq!(erase_again(erasure, logged).await?, Erased::Newer);
    let withdrawn: Option<Timestamp> = db::table("meeting_consents")
        .filter(db::col("attendee_id").eq(written.scene.grace.id))
        .filter(db::col("kind").eq("transcript"))
        .value("withdrawn_at")
        .await?;
    assert_eq!(withdrawn, None);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_deleted_recording_and_transcript_go_again_once(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let written = written(&app).await?;
    let events = event::fake();
    let id = written.scene.id;
    let recording = recording().await?;
    app.travel(1.hours());
    let logged = now();
    let recording_deleted = Erasure::RecordingDeleted { meeting: id, recording };
    let transcript_deleted = Erasure::TranscriptDeleted {
        meeting: id,
        transcript: written.transcript,
    };

    assert_eq!(erase_again(recording_deleted, logged).await?, Erased::Again);
    assert_eq!(erase_again(transcript_deleted, logged).await?, Erased::Again);
    assert_eq!(erase_again(recording_deleted, logged).await?, Erased::Already);
    assert_eq!(erase_again(transcript_deleted, logged).await?, Erased::Already);

    assert_eq!(count("meeting_recordings").await?, 0);
    assert_eq!(count("meeting_recording_tracks").await?, 0);
    assert_eq!(count("meeting_transcripts").await?, 0);
    assert_eq!(count("meeting_transcript_lines").await?, 0);
    events.assert_dispatched_where::<RecordingDeleted>(|deleted| {
        deleted.recording_id == recording && deleted.by.is_none()
    });
    events.assert_dispatched_where::<TranscriptDeleted>(|deleted| {
        deleted.transcript_id == written.transcript && deleted.by.is_none()
    });
    events.assert_dispatched_times::<RecordingDeleted>(1);
    events.assert_dispatched_times::<TranscriptDeleted>(1);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recording_and_transcript_under_a_key_given_out_again_stay(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let logged = now() - 1.hours();
    let written = written(&app).await?;
    let id = written.scene.id;
    let recording = recording().await?;

    let again = erase_again(Erasure::RecordingDeleted { meeting: id, recording }, logged).await?;
    assert_eq!(again, Erased::Newer);
    let transcript_deleted = Erasure::TranscriptDeleted {
        meeting: id,
        transcript: written.transcript,
    };
    assert_eq!(erase_again(transcript_deleted, logged).await?, Erased::Newer);

    assert_eq!(count("meeting_recordings").await?, 1);
    assert_eq!(count("meeting_transcript_lines").await?, 3);
    Ok(())
}

#[laravel::test(app = web::create_app)]
async fn a_recording_still_recorded_waits_until_it_ended(app: Application) -> laravel::Result<()> {
    let _broadcasts = broadcast::fake();
    let _queue = queue::fake();
    let scene = Scene::new().await?;
    scene.consents(attending(&scene.ada)).await?;
    scene.starts(&app).await?;
    app.travel(1.hours());
    let recording_deleted = Erasure::RecordingDeleted {
        meeting: scene.id,
        recording: recording().await?,
    };

    let refused = erase_again(recording_deleted, now()).await.unwrap_err();

    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(count("meeting_recordings").await?, 1);
    Ok(())
}
