use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meetings", |table| {
            table.timestamp("last_activity_at").change();
        })
        .await
}
