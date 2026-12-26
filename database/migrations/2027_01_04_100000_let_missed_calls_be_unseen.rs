use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_participants", |table| {
            // Set when a call is missed, until the one called looks at their calls. Calls missed before count as seen.
            table.boolean("is_unseen").default(false);
            // The counter on every page.
            table.index(["member_kind", "member_id", "is_unseen"]);
        })
        .await
}
