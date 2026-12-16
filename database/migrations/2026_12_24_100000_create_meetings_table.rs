use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meetings", |table| {
            table.id();
            table.string("kind").length(16);
            table.string("title").length(120).nullable();
            table.string("room_name").length(32).unique();
            table.foreign_id("conversation_id").nullable().references("chat_conversations").null_on_delete();
            // The conversation of a huddle while it runs: the database keeps one running huddle per conversation,
            // however many members start one at the same time.
            table.big_integer("running_key").nullable().unique();
            table.string("context_kind").length(32).nullable();
            table.big_integer("context_id").nullable();
            table.timestamp("starts_at").nullable();
            table.timestamp("ends_at").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("ended_at").nullable();
            table.boolean("allows_guests").default(false);
            table.string("created_by_kind").length(8);
            table.big_integer("created_by_id");
            table.timestamps();

            table.check("meetings_kind_check", col("kind").is_in(["instant", "scheduled", "call"]));
            table.check("meetings_created_by_kind_check", col("created_by_kind").is_in(["person", "agent"]));
            table.check(
                "meetings_running_check",
                col("running_key").is_null() | (col("kind").eq("instant") & col("ended_at").is_null()),
            );
            table.check(
                "meetings_context_check",
                (col("context_kind").is_null() & col("context_id").is_null())
                    | (col("context_kind").is_not_null() & col("context_id").is_not_null()),
            );

            table.index(["starts_at", "id"]);
            table.index(["context_kind", "context_id"]);
        })
        .await
}
