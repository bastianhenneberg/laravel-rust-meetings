use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_transcripts", |table| {
            table.id();
            // A meeting with transcripts can't be deleted before them, as with its recordings.
            table.foreign_id("meeting_id").references("meetings").restrict_on_delete();
            // The recording it was written from: its sound goes after a month, the transcript stays longer.
            table
                .foreign_id("recording_id")
                .nullable()
                .unique()
                .references("meeting_recordings")
                .null_on_delete();
            // When the recording started: the time every line is counted from.
            table.timestamp("started_at");
            table.timestamp("ended_at").nullable();
            // When every track of it was written down, or given up.
            table.timestamp("ready_at").nullable();
            // How many tracks couldn't be written down.
            table.integer("missing_parts").default(0);

            table.index(["meeting_id"]);
            // How long a transcript is kept counts from the end of its recording.
            table.index(["ended_at"]);
        })
        .await
}
