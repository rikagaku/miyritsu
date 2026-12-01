use super::*;

fn row_to_preset(row: &sqlx::sqlite::SqliteRow) -> AutoReportPreset {
    let already_reported: String = row.get("already_reported");
    AutoReportPreset {
        id: row.get("id"),
        guild_id: row.get("guild_id"),
        name: row.get("name"),
        kind: row.get::<String, _>("kind").parse().unwrap_or_default(),
        chat_id: row.get("chat_id"),
        log_chat_id: row.get("log_chat_id"),
        emoji: row.get("emoji"),
        emoji_id: row.get("emoji_id"),
        custom_emoji: row.get::<i64, _>("custom_emoji") != 0,
        react_new_messages: row.get::<i64, _>("react_new_messages") != 0,
        already_reported: serde_json::from_str(&already_reported).unwrap_or_default(),
    }
}

#[async_trait]
impl PresetRepository for SqlitePresetRepository {
    async fn create(&self, preset: AutoReportPreset) -> Result<AutoReportPreset, BotErr> {
        ensure_guild(&self.pool, &preset.guild_id).await?;

        let reported =
            serde_json::to_string(&preset.already_reported).unwrap_or_else(|_| "[]".into());

        sqlx::query(
            "INSERT INTO auto_report_presets
                (id, guild_id, name, kind, chat_id, log_chat_id, emoji, emoji_id,
                 custom_emoji, react_new_messages, already_reported)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(&preset.id)
        .bind(&preset.guild_id)
        .bind(&preset.name)
        .bind(preset.kind.to_string())
        .bind(&preset.chat_id)
        .bind(&preset.log_chat_id)
        .bind(&preset.emoji)
        .bind(&preset.emoji_id)
        .bind(preset.custom_emoji as i64)
        .bind(preset.react_new_messages as i64)
        .bind(&reported)
        .execute(&self.pool)
        .await?;

        Ok(preset)
    }

    async fn list(&self, guild_id: &str) -> Result<Vec<AutoReportPreset>, BotErr> {
        let rows =
            sqlx::query("SELECT * FROM auto_report_presets WHERE guild_id = ?1 ORDER BY name ASC")
                .bind(guild_id)
                .fetch_all(&self.pool)
                .await?;

        Ok(rows.iter().map(row_to_preset).collect())
    }

    async fn delete(&self, guild_id: &str, name: &str) -> Result<(), BotErr> {
        sqlx::query("DELETE FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2")
            .bind(guild_id)
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn mark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<(), BotErr> {
        let row = sqlx::query(
            "SELECT already_reported FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Err(BotErr::new(
                format!("preset `{name}` not found"),
                ErrorKind::NotFound,
                crate::handlers::error::ErrorOrigin::User,
            ));
        };

        let raw: String = row.get("already_reported");
        let mut reported: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        if !reported.iter().any(|id| id == message_id) {
            reported.push(message_id.to_string());
        }

        sqlx::query(
            "UPDATE auto_report_presets SET already_reported = ?3
             WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .bind(serde_json::to_string(&reported).unwrap_or_else(|_| "[]".into()))
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn unmark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<bool, BotErr> {
        let row = sqlx::query(
            "SELECT already_reported FROM auto_report_presets WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Err(BotErr::new(
                format!("preset `{name}` not found"),
                ErrorKind::NotFound,
                crate::handlers::error::ErrorOrigin::User,
            ));
        };

        let raw: String = row.get("already_reported");
        let mut reported: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        let before = reported.len();
        reported.retain(|id| id != message_id);

        if reported.len() == before {
            return Ok(false);
        }

        sqlx::query(
            "UPDATE auto_report_presets SET already_reported = ?3
             WHERE guild_id = ?1 AND name = ?2",
        )
        .bind(guild_id)
        .bind(name)
        .bind(serde_json::to_string(&reported).unwrap_or_else(|_| "[]".into()))
        .execute(&self.pool)
        .await?;

        Ok(true)
    }
}
