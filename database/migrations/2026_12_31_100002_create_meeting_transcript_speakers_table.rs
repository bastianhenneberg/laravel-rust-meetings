use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_transcript_speakers", |table| {
            table.id();
            table.foreign_id("transcript_id").references("meeting_transcripts").cascade_on_delete();
            table.string("attendee_kind").length(8);
            table.big_integer("attendee_id");
            // Their name as it was in the meeting: a guest's row may go, and a person may be renamed.
            table.string("name").length(255);

            table.check(
                "meeting_transcript_speakers_attendee_kind_check",
                col("attendee_kind").is_in(["person", "agent", "guest"]),
            );
            table
                .unique(["transcript_id", "attendee_kind", "attendee_id"])
                .name("meeting_transcript_speakers_attendee_unique");
            table.index(["attendee_kind", "attendee_id"]);
        })
        .await
}
