use super::*;

#[async_trait]
impl UserRepository for SqliteUserRepository {
    async fn upsert(&self, id: &str, is_moderator: bool) -> Result<User, BotErr> {
        sqlx::query(
            "INSERT INTO users (id, is_moderator) VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET is_moderator = excluded.is_moderator",
        )
        .bind(id)
        .bind(is_moderator as i64)
        .execute(&self.pool)
        .await?;

        Ok(User {
            id: id.to_string(),
            is_moderator,
        })
    }

    async fn find(&self, id: &str) -> Result<Option<User>, BotErr> {
        let row = sqlx::query("SELECT id, is_moderator FROM users WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|row| User {
            id: row.get("id"),
            is_moderator: row.get::<i64, _>("is_moderator") != 0,
        }))
    }
}
