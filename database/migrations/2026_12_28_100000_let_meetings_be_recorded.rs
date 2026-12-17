use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meetings", |table| {
            table.boolean("allows_recording").default(false);
        })
        .await
}
