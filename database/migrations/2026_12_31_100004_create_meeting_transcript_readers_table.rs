use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_transcript_readers", |table| {
            table.id();
            // Who was in the room while it was recorded: they may read the transcript, for as long as it is kept.
            table.foreign_id("transcript_id").references("meeting_transcripts").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");

            table.check(
                "meeting_transcript_readers_member_kind_check",
                col("member_kind").is_in(["person", "agent"]),
            );
            table
                .unique(["transcript_id", "member_kind", "member_id"])
                .name("meeting_transcript_readers_member_unique");
            table.index(["member_kind", "member_id"]);
        })
        .await
}
