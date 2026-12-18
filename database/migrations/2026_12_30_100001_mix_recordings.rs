use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_recordings", |table| {
            // Since when the media server can't record whoever consented, while the recording runs.
            table.timestamp("unavailable_since").nullable();
            // The sound of everyone recorded, mixed into one encrypted file, and its key.
            table.string("mix_file").length(64).nullable().unique();
            table.text("mix_key").nullable();
            table.timestamp("mixed_at").nullable();
            table.big_integer("duration_ms").nullable();
            // A track was stored or deleted since the last mix.
            table.boolean("needs_mix").default(false);
        })
        .await?;
    tx.schema()
        .alter("meeting_recordings", |table| {
            table.check(
                "meeting_recordings_mix_check",
                (col("mix_file").is_null() & col("mix_key").is_null() & col("mixed_at").is_null())
                    | (col("mix_file").is_not_null() & col("mix_key").is_not_null() & col("mixed_at").is_not_null()),
            );
        })
        .await
}
