use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.drop_check("meeting_recording_tracks_stored_check");
        })
        .await?;
    // A lost track may keep its file and key: a file whose seal broke on the disk stays, for whoever looks into it.
    tx.schema()
        .alter("meeting_recording_tracks", |table| {
            table.check(
                "meeting_recording_tracks_stored_check",
                (col("state").is_in(["stored", "lost"])
                    & col("sealed_file").is_not_null()
                    & col("key").is_not_null()
                    & col("stored_at").is_not_null())
                    | (col("state").ne("stored") & col("sealed_file").is_null() & col("key").is_null()),
            );
        })
        .await
}
