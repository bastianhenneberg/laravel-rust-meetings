use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_member_settings", |table| {
            table.id();
            // Only who changed something has a row.
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.boolean("ring_sound").default(true);

            table.check("meeting_member_settings_member_kind_check", col("member_kind").is_in(["person", "agent"]));
            table.unique(["member_kind", "member_id"]);
        })
        .await
}
