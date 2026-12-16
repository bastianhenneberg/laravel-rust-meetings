use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("meeting_participants", |table| {
            table.id();
            table.foreign_id("meeting_id").references("meetings").cascade_on_delete();
            table.string("member_kind").length(8);
            table.big_integer("member_id");
            table.string("role").length(8);
            table.string("call_state").length(8).nullable();
            table.timestamp("invited_at");
            table.timestamp("joined_at").nullable();
            table.timestamp("left_at").nullable();
            table.boolean("is_present").default(false);

            table.check("meeting_participants_member_kind_check", col("member_kind").is_in(["person", "agent"]));
            table.check("meeting_participants_role_check", col("role").is_in(["host", "member"]));
            table.check(
                "meeting_participants_call_state_check",
                col("call_state").is_null() | col("call_state").is_in(["ringing", "accepted", "declined", "missed"]),
            );

            table.unique(["meeting_id", "member_kind", "member_id"]);
            // A member's meetings.
            table.index(["member_kind", "member_id", "meeting_id"]);
        })
        .await
}
