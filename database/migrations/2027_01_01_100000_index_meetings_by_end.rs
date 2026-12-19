use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meetings", |table| {
            // How long a meeting is kept counts from its end.
            table.index(["ended_at"]);
        })
        .await
}
