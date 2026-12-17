use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_recording_tracks", |table| {
            table.id();
            table.foreign_id("recording_id").references("meeting_recordings").restrict_on_delete();
            // No track without the consent it is recorded with.
            table.foreign_id("consent_id").references("meeting_consents").restrict_on_delete();
            table.string("state").length(16);
            table.string("media_track_id").length(64);
            // The media server's track while it is recorded: the database keeps one open recording of it, however many
            // jobs start one at the same time.
            table.string("open_track_id").length(64).nullable().unique();
            table.string("capture_id").length(64).nullable().unique();
            table.string("file").length(64).unique();
            table.timestamp("created_at");
            table.timestamp("started_at").nullable();
            table.timestamp("ended_at").nullable();
            // When the attendee withdrew the consent: what was recorded of them until then is to be deleted.
            table.timestamp("withdrawn_at").nullable();

            table.check(
                "meeting_recording_tracks_state_check",
                col("state").is_in(["starting", "recording", "ended", "failed"]),
            );
            table.check(
                "meeting_recording_tracks_open_check",
                (col("state").is_in(["starting", "recording"])
                    & col("open_track_id").is_not_null()
                    & col("ended_at").is_null())
                    | (col("state").is_in(["ended", "failed"])
                        & col("open_track_id").is_null()
                        & col("ended_at").is_not_null()),
            );

            table.index(["recording_id"]);
            table.index(["consent_id"]);
        })
        .await
}
