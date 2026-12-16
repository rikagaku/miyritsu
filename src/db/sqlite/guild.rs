use super::*;

#[async_trait]
impl GuildRepository for SqliteGuildRepository {
    async fn upsert(&self, id: &str, name: &str) -> Result<Guild, BotErr> {
        sqlx::query(
            "INSERT INTO guilds (id, name) VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name",
        )
        .bind(id)
        .bind(name)
        .execute(&self.pool)
        .await?;

        Ok(Guild {
            id: id.to_string(),
            name: name.to_string(),
            log_channel_id: None,
            pearl_channel_id: None,
        })
    }

    async fn find(&self, id: &str) -> Result<Option<Guild>, BotErr> {
        let row = sqlx::query(
            "SELECT id, name, log_channel_id, pearl_channel_id FROM guilds WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| Guild {
            id: row.get("id"),
            name: row.get("name"),
            log_channel_id: row.get("log_channel_id"),
            pearl_channel_id: row.get("pearl_channel_id"),
        }))
    }

    async fn set_log_channel(&self, id: &str, channel_id: Option<&str>) -> Result<(), BotErr> {
        ensure_guild(&self.pool, id).await?;

        sqlx::query("UPDATE guilds SET log_channel_id = ?2 WHERE id = ?1")
            .bind(id)
            .bind(channel_id)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn set_pearl_channel(&self, id: &str, channel_id: Option<&str>) -> Result<(), BotErr> {
        ensure_guild(&self.pool, id).await?;

        sqlx::query("UPDATE guilds SET pearl_channel_id = ?2 WHERE id = ?1")
            .bind(id)
            .bind(channel_id)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}
