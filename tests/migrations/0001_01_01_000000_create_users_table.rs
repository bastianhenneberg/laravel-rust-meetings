use laravel::db::Transaction;

/// The application's accounts, each with the abilities in meetings it was given.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name");
            table.string("password");
            table.remember_token();
            table.string("abilities").default("");
        })
        .await
}
