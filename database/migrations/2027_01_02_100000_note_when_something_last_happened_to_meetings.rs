use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meetings", |table| {
            // When something last happened to the meeting: a scheduled one without a planned time misses it a while
            // after, and a huddle's room isn't asked about right after someone joined.
            table.timestamp("last_activity_at").nullable();
        })
        .await
}
