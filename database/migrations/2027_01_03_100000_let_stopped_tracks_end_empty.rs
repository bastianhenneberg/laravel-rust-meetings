use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.drop_check("meeting_recording_tracks_state_check");
            table.drop_check("meeting_recording_tracks_open_check");
            // When the media server was first asked to stop it: its answer may take a while, the recording doesn't.
            table.timestamp("stopped_at").nullable();
        })
        .await?;
    // A track stopped before the media server wrote any of it ends empty: closed, with nothing missing.
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.check(
                "meeting_recording_tracks_state_check",
                col("state").is_in(["starting", "waiting", "recording", "ended", "stored", "failed", "lost", "empty"]),
            );
            table.check(
                "meeting_recording_tracks_open_check",
                (col("state").is_in(["starting", "waiting", "recording"])
                    & col("open_track_id").is_not_null()
                    & col("ended_at").is_null())
                    | (col("state").is_in(["ended", "stored", "failed", "lost", "empty"])
                        & col("open_track_id").is_null()
                        & col("ended_at").is_not_null()),
            );
        })
        .await
}
