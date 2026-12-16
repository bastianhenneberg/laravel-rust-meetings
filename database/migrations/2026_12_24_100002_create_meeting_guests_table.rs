use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_guests", |table| {
            table.id();
            table.foreign_id("meeting_id").references("meetings").cascade_on_delete();
            table.string("name").length(80);
            table.timestamp("consent_at");
            table.timestamp("arrived_at");
            table.timestamp("admitted_at").nullable();
            table.timestamp("turned_away_at").nullable();
            table.timestamp("joined_at").nullable();
            table.timestamp("left_at").nullable();
            table.boolean("is_present").default(false);

            table.index(["meeting_id", "id"]);
        })
        .await
}
