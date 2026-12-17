use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_recordings", |table| {
            table.id();
            // A meeting with recordings can't be deleted before them: their files would stay behind unseen.
            table.foreign_id("meeting_id").references("meetings").restrict_on_delete();
            table.string("state").length(16);
            // The meeting while it is recorded: the database keeps one running recording per meeting, however many
            // hosts start one at the same time.
            table.big_integer("running_key").nullable().unique();
            table.string("started_by_kind").length(8);
            table.big_integer("started_by_id");
            table.timestamp("started_at");
            table.timestamp("ended_at").nullable();

            table.check("meeting_recordings_state_check", col("state").is_in(["running", "ended"]));
            table.check(
                "meeting_recordings_started_by_kind_check",
                col("started_by_kind").is_in(["person", "agent"]),
            );
            table.check(
                "meeting_recordings_running_check",
                (col("state").eq("running") & col("running_key").is_not_null() & col("ended_at").is_null())
                    | (col("state").eq("ended") & col("running_key").is_null() & col("ended_at").is_not_null()),
            );

            table.index(["meeting_id"]);
            // How long a recording is kept counts from its end.
            table.index(["ended_at"]);
        })
        .await
}
