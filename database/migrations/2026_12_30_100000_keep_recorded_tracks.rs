use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.drop_check("meeting_recording_tracks_state_check");
            table.drop_check("meeting_recording_tracks_open_check");
            // A track the media server refused waits, with its file name, until it is asked again.
            table.integer("attempts").default(0);
            table.timestamp("retry_at").nullable();
            // When the media server was last asked for it.
            table.timestamp("requested_at").nullable();
            // The encrypted file and its key, the key itself encrypted with the application's key.
            table.string("sealed_file").nullable();
            table.text("key").nullable();
            table.timestamp("stored_at").nullable();
            table.index(["state", "retry_at"]);
        })
        .await?;
    // On its own: the checks name the columns the step before adds.
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.check(
                "meeting_recording_tracks_state_check",
                col("state").is_in(["starting", "waiting", "recording", "ended", "stored", "failed", "lost"]),
            );
            table.check(
                "meeting_recording_tracks_open_check",
                (col("state").is_in(["starting", "waiting", "recording"])
                    & col("open_track_id").is_not_null()
                    & col("ended_at").is_null())
                    | (col("state").is_in(["ended", "stored", "failed", "lost"])
                        & col("open_track_id").is_null()
                        & col("ended_at").is_not_null()),
            );
            table.check(
                "meeting_recording_tracks_stored_check",
                (col("state").eq("stored")
                    & col("sealed_file").is_not_null()
                    & col("key").is_not_null()
                    & col("stored_at").is_not_null())
                    | (col("state").ne("stored") & col("sealed_file").is_null() & col("key").is_null()),
            );
            table.check(
                "meeting_recording_tracks_waiting_check",
                col("state").ne("waiting") | col("retry_at").is_not_null(),
            );
        })
        .await
}
