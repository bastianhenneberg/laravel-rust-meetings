use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let driver = tx.driver();
    tx.schema()
        .create("meeting_transcript_lines", |table| {
            table.id();
            table.foreign_id("transcript_id").references("meeting_transcripts").cascade_on_delete();
            table.foreign_id("speaker_id").references("meeting_transcript_speakers").cascade_on_delete();
            // From the start of the recording: ordered by it, the lines of every speaker read as one conversation.
            table.big_integer("start_ms");
            table.big_integer("end_ms");
            table.text("text");

            table.index(["transcript_id", "start_ms"]);
            table.index(["speaker_id"]);
            // SQLite has no full-text index; a search there reads the column with `like`.
            match driver {
                Driver::Postgres => {
                    table.full_text(["text"]).language("german");
                }
                Driver::MySql | Driver::MariaDb => {
                    table.full_text(["text"]);
                }
                Driver::Sqlite => {}
            }
        })
        .await
}
