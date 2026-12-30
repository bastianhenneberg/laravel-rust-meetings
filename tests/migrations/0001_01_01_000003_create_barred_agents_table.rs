use laravel::db::Transaction;

/// The application's agents that may not be in meetings; every other one may.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("barred_agents", |table| {
            table.id();
            table.big_integer("agent_id");
        })
        .await
}
