use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_consent_answers", |table| {
            table.id();
            // Every answer ever given, never changed: the proof of a consent and of its withdrawal.
            table.foreign_id("consent_id").references("meeting_consents").cascade_on_delete();
            table.string("answer").length(16);
            table.timestamp("answered_at");
            // Who answered: the attendee, or a host on their request.
            table.string("by_kind").length(8);
            table.big_integer("by_id");

            table.check(
                "meeting_consent_answers_answer_check",
                col("answer").is_in(["given", "declined", "withdrawn"]),
            );
            table.check(
                "meeting_consent_answers_by_kind_check",
                col("by_kind").is_in(["person", "agent", "guest"]),
            );
            table.index(["consent_id"]);
        })
        .await?;
    // What the consents kept so far, each answered by its attendee.
    for sql in [
        "insert into meeting_consent_answers (consent_id, answer, answered_at, by_kind, by_id) \
         select id, 'given', given_at, attendee_kind, attendee_id from meeting_consents where given_at is not null",
        "insert into meeting_consent_answers (consent_id, answer, answered_at, by_kind, by_id) \
         select id, 'declined', declined_at, attendee_kind, attendee_id from meeting_consents \
         where declined_at is not null",
        "insert into meeting_consent_answers (consent_id, answer, answered_at, by_kind, by_id) \
         select id, 'withdrawn', withdrawn_at, attendee_kind, attendee_id from meeting_consents \
         where withdrawn_at is not null",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
