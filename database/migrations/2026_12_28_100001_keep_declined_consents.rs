use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("meeting_consents", |table| {
            table.timestamp("given_at").nullable().change();
            table.timestamp("declined_at").nullable();
        })
        .await?;
    // On its own: the check names the column the step before adds.
    tx.schema()
        .alter("meeting_consents", |table| {
            table.check(
                "meeting_consents_answer_check",
                (col("given_at").is_not_null() & col("declined_at").is_null())
                    | (col("given_at").is_null() & col("declined_at").is_not_null() & col("withdrawn_at").is_null()),
            );
        })
        .await
}
