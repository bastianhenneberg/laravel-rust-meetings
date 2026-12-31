use laravel::db::Transaction;

// Since 0.17.0 the application's answer says who may be in meetings, and nothing reads the list any more.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().drop("meeting_suspended_members").await
}
