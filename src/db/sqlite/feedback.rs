use super::*;

#[async_trait]
impl FeedbackRepository for SqliteFeedbackRepository {
    async fn add(&self, feedback: NewFeedback) -> Result<Feedback, BotErr> {
        let id = uuid::Uuid::new_v4().to_string();

        // Feedback from DMs has no guild to reference (and no FK on this table).
        sqlx::query(
            "INSERT INTO feedback (id, guild_id, author_id, message, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(&id)
        .bind(&feedback.guild_id)
        .bind(&feedback.author_id)
        .bind(&feedback.message)
        .bind(to_millis(feedback.created_at))
        .execute(&self.pool)
        .await?;

        Ok(Feedback {
            id,
            guild_id: feedback.guild_id,
            author_id: feedback.author_id,
            message: feedback.message,
            created_at: feedback.created_at,
        })
    }

    async fn list(&self) -> Result<Vec<Feedback>, BotErr> {
        let rows = sqlx::query(
            "SELECT id, guild_id, author_id, message, created_at
             FROM feedback ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| Feedback {
                id: row.get("id"),
                guild_id: row.get("guild_id"),
                author_id: row.get("author_id"),
                message: row.get("message"),
                created_at: from_millis(row.get("created_at")),
            })
            .collect())
    }
}
