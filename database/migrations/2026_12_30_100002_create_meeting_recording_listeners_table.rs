use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_recording_listeners", |table| {
            table.id();
            // Who was in the room while it was recorded: they may listen to it later.
            table.foreign_id("recording_id").references("meeting_recordings").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");

            table.check(
                "meeting_recording_listeners_member_kind_check",
                col("member_kind").is_in(["person", "agent"]),
            );
            table
                .unique(["recording_id", "member_kind", "member_id"])
                .name("meeting_recording_listeners_member_unique");
            table.index(["member_kind", "member_id"]);
        })
        .await
}
