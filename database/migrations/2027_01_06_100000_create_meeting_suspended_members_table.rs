use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_suspended_members", |table| {
            table.id();
            // Whose account the application suspended: a row for as long as it is.
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.timestamp("suspended_at");

            table.check(
                "meeting_suspended_members_member_kind_check",
                col("member_kind").is_in(["person", "agent"]),
            );
            table.unique(["member_kind", "member_id"]);
        })
        .await
}
