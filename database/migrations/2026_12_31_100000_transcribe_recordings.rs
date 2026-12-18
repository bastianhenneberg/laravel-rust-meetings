use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_recordings", |table| {
            // What the host asked everyone for when they started it: their sound, a transcript of what they say, or
            // both.
            table.boolean("asks_sound").default(true);
            table.boolean("asks_transcript").default(false);
        })
        .await?;
    tx.schema()
        .alter("meeting_recordings", |table| {
            table.check(
                "meeting_recordings_asks_check",
                col("asks_sound").eq(true) | col("asks_transcript").eq(true),
            );
        })
        .await?;
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            // The consent to a transcript the track was started with: what it records of them is written down.
            table
                .foreign_id("transcript_consent_id")
                .nullable()
                .references("meeting_consents")
                .restrict_on_delete();
            // Whether its sound is kept to listen to and mixed: only with a consent to the recording, until it is
            // withdrawn. A track recorded for the transcript alone is deleted once it is written down.
            table.boolean("keeps_sound").default(true);
            table.string("transcript_state").length(16).nullable();
            // How far the transcript of the track is written, in milliseconds from its start: a run that broke off
            // goes on from there.
            table.big_integer("transcribed_until_ms").default(0);
            // When a run last took it on: one that didn't finish by its time limit is taken for lost.
            table.timestamp("transcribing_since").nullable();
            table.index(["transcript_state"]);
            table.index(["transcript_consent_id"]);
        })
        .await?;
    // On its own: the checks name the columns the step before adds.
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.check(
                "meeting_recording_tracks_transcript_state_check",
                col("transcript_state").is_in(["pending", "done", "failed", "withdrawn"]),
            );
            table.check(
                "meeting_recording_tracks_transcript_check",
                (col("transcript_consent_id").is_null() & col("transcript_state").is_null())
                    | (col("transcript_consent_id").is_not_null() & col("transcript_state").is_not_null()),
            );
            // A track records for something: its sound, its transcript, or both.
            table.check(
                "meeting_recording_tracks_purpose_check",
                col("keeps_sound").eq(true) | col("transcript_state").is_not_null(),
            );
        })
        .await
}
