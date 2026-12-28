use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_transcripts", |table| {
            // Who started a call's or a huddle's recording may delete its transcript, months after the recording is gone.
            // Transcripts from before are of scheduled meetings, whose hosts may.
            table.string("started_by_kind").length(8).nullable();
            table.big_integer("started_by_id").nullable();
        })
        .await
}
