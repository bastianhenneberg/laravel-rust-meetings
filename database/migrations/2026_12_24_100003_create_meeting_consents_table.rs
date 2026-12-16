use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_consents", |table| {
            table.id();
            table.foreign_id("meeting_id").references("meetings").cascade_on_delete();
            table.string("attendee_kind").length(8);
            table.big_integer("attendee_id");
            table.string("kind").length(16);
            table.timestamp("given_at");
            // A withdrawn consent keeps its row: when it was given and withdrawn is what the record shows.
            table.timestamp("withdrawn_at").nullable();

            table.check(
                "meeting_consents_attendee_kind_check",
                col("attendee_kind").is_in(["person", "agent", "guest"]),
            );
            table.check("meeting_consents_kind_check", col("kind").is_in(["recording", "transcript"]));

            table
                .unique(["meeting_id", "attendee_kind", "attendee_id", "kind"])
                .name("meeting_consents_attendee_kind_unique");
        })
        .await
}
