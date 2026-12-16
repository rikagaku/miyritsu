use super::*;

#[async_trait]
impl CommandPermissionRepository for SqliteCommandPermissionRepository {
    async fn ensure(&self, guild_id: &str, commands: &[&str]) -> Result<(), BotErr> {
        ensure_guild(&self.pool, guild_id).await?;

        for command in commands {
            sqlx::query(
                "INSERT OR IGNORE INTO command_permissions
                    (guild_id, command_name, allowed, min_viewer)
                 VALUES (?1, ?2, 'private', 'private')",
            )
            .bind(guild_id)
            .bind(command)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    async fn get(
        &self,
        guild_id: &str,
        command_name: &str,
    ) -> Result<Option<CommandPermission>, BotErr> {
        let row = sqlx::query(
            "SELECT guild_id, command_name, allowed, min_viewer
             FROM command_permissions WHERE guild_id = ?1 AND command_name = ?2",
        )
        .bind(guild_id)
        .bind(command_name)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| CommandPermission {
            guild_id: row.get("guild_id"),
            command_name: row.get("command_name"),
            allowed: row.get("allowed"),
            min_viewer: row.get("min_viewer"),
        }))
    }

    async fn list(&self, guild_id: &str) -> Result<Vec<CommandPermission>, BotErr> {
        let rows = sqlx::query(
            "SELECT guild_id, command_name, allowed, min_viewer
             FROM command_permissions WHERE guild_id = ?1",
        )
        .bind(guild_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| CommandPermission {
                guild_id: row.get("guild_id"),
                command_name: row.get("command_name"),
                allowed: row.get("allowed"),
                min_viewer: row.get("min_viewer"),
            })
            .collect())
    }

    async fn set_allowed(
        &self,
        guild_id: &str,
        command_name: &str,
        allowed: &str,
    ) -> Result<(), BotErr> {
        sqlx::query(
            "UPDATE command_permissions SET allowed = ?3
             WHERE guild_id = ?1 AND command_name = ?2",
        )
        .bind(guild_id)
        .bind(command_name)
        .bind(allowed)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn set_min_viewer(
        &self,
        guild_id: &str,
        command_name: &str,
        min_viewer: &str,
    ) -> Result<(), BotErr> {
        sqlx::query(
            "UPDATE command_permissions SET min_viewer = ?3
             WHERE guild_id = ?1 AND command_name = ?2",
        )
        .bind(guild_id)
        .bind(command_name)
        .bind(min_viewer)
        .execute(&self.pool)
        .await?;

        Ok(())
    }
}
