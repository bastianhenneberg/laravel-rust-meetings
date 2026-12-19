use laravel::db::Transaction;

/// What happened to each meeting before, as far as its rows still tell: it was created, a guest arrived, was let in or
/// turned away, or someone was invited. Who joined or was taken out and which guest links were handed out, they don't.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "UPDATE meetings SET last_activity_at = created_at",
        "UPDATE meetings SET last_activity_at = (SELECT MAX(arrived_at) FROM meeting_guests \
         WHERE meeting_guests.meeting_id = meetings.id) WHERE last_activity_at < (SELECT MAX(arrived_at) \
         FROM meeting_guests WHERE meeting_guests.meeting_id = meetings.id)",
        "UPDATE meetings SET last_activity_at = (SELECT MAX(admitted_at) FROM meeting_guests \
         WHERE meeting_guests.meeting_id = meetings.id) WHERE last_activity_at < (SELECT MAX(admitted_at) \
         FROM meeting_guests WHERE meeting_guests.meeting_id = meetings.id)",
        "UPDATE meetings SET last_activity_at = (SELECT MAX(turned_away_at) FROM meeting_guests \
         WHERE meeting_guests.meeting_id = meetings.id) WHERE last_activity_at < (SELECT MAX(turned_away_at) \
         FROM meeting_guests WHERE meeting_guests.meeting_id = meetings.id)",
        "UPDATE meetings SET last_activity_at = (SELECT MAX(invited_at) FROM meeting_participants \
         WHERE meeting_participants.meeting_id = meetings.id) WHERE last_activity_at < (SELECT MAX(invited_at) \
         FROM meeting_participants WHERE meeting_participants.meeting_id = meetings.id)",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
