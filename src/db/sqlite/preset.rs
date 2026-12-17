use super::*;

use crate::db::domain::PresetKind;

fn row_to_preset(row: &sqlx::sqlite::SqliteRow) -> Result<AutoReportPreset, BotErr> {
    // A corrupted kind must not silently become a Report preset (#91):
    // the row is skipped with a warning instead of guessed.
    let kind: PresetKind = row.get::<String, _>("kind").parse().map_err(|_| {
        BotErr::new(
            format!(
                "preset `{}` has an unknown kind",
                row.get::<String, _>("name")
            ),
            crate::handlers::error::ErrorKind::CorruptedFile,
            crate::handlers::error::ErrorOrigin::Internal,
        )
    })?;

    Ok(AutoReportPreset {
        id: row.get("id"),
        guild_id: row.get("guild_id"),
        name: row.get("name"),
        kind,
        chat_id: row.get("chat_id"),
        log_chat_id: row.get("log_chat_id"),
        emoji: row.get("emoji"),
        emoji_id: row.get("emoji_id"),
        custom_emoji: row.get::<i64, _>("custom_emoji") != 0,
        react_new_messages: row.get::<i64, _>("react_new_messages") != 0,
    })
}

#[async_trait]
impl PresetRepository for SqlitePresetRepository {
    async fn create(&self, preset: AutoReportPreset) -> Result<AutoReportPreset, BotErr> {
        ensure_guild(&self.pool, &preset.guild_id).await?;

        sqlx::query(
            "INSERT INTO auto_report_presets
                (id, guild_id, name, kind, chat_id, log_chat_id, emoji, emoji_id,
                 custom_emoji, react_new_messages)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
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

        rows.iter()
            .map(|row| match row_to_preset(row) {
                Ok(preset) => Ok(Some(preset)),
                Err(err) => {
                    // Corrupted data must not take the listing down, but
                    // it is never silently guessed either (#91).
                    tracing::warn!(%err, "skipping a preset with corrupt data");
                    Ok(None)
                }
            })
            .filter_map(Result::transpose)
            .collect()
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
        reporter_id: &str,
    ) -> Result<bool, BotErr> {
        ensure_guild(&self.pool, guild_id).await?;

        // INSERT OR IGNORE is the atomic claim (#94): the primary key carries
        // the reporter, so the same person claiming again is a no-op while
        // different people claim freely.
        let result = sqlx::query(
            "INSERT OR IGNORE INTO reported_messages (guild_id, preset_name, message_id, reporter_id)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .bind(reporter_id)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() == 1)
    }

    async fn unmark_reported(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<bool, BotErr> {
        let result = sqlx::query(
            "DELETE FROM reported_messages
             WHERE guild_id = ?1 AND preset_name = ?2 AND message_id = ?3",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn unmark_own_report(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
        reporter_id: &str,
    ) -> Result<bool, BotErr> {
        let result = sqlx::query(
            "DELETE FROM reported_messages
             WHERE guild_id = ?1 AND preset_name = ?2 AND message_id = ?3 AND reporter_id = ?4",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .bind(reporter_id)
        .execute(&self.pool)
        .await?;

        Ok(result.rows_affected() > 0)
    }

    async fn reporter_count(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<u64, BotErr> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS count FROM reported_messages
             WHERE guild_id = ?1 AND preset_name = ?2 AND message_id = ?3",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(row.get::<i64, _>("count") as u64)
    }

    async fn report_log(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
    ) -> Result<Option<(String, String)>, BotErr> {
        let row = sqlx::query(
            "SELECT log_channel_id, log_message_id FROM report_logs
             WHERE guild_id = ?1 AND preset_name = ?2 AND message_id = ?3",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| (row.get("log_channel_id"), row.get("log_message_id"))))
    }

    async fn set_report_log(
        &self,
        guild_id: &str,
        name: &str,
        message_id: &str,
        log_channel_id: &str,
        log_message_id: &str,
    ) -> Result<(), BotErr> {
        ensure_guild(&self.pool, guild_id).await?;

        sqlx::query(
            "INSERT INTO report_logs (guild_id, preset_name, message_id, log_channel_id, log_message_id)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(guild_id, preset_name, message_id)
             DO UPDATE SET log_channel_id = ?4, log_message_id = ?5",
        )
        .bind(guild_id)
        .bind(name)
        .bind(message_id)
        .bind(log_channel_id)
        .bind(log_message_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn move_reports(
        &self,
        guild_id: &str,
        old_name: &str,
        new_name: &str,
    ) -> Result<(), BotErr> {
        sqlx::query(
            "UPDATE reported_messages SET preset_name = ?3
             WHERE guild_id = ?1 AND preset_name = ?2",
        )
        .bind(guild_id)
        .bind(old_name)
        .bind(new_name)
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "UPDATE report_logs SET preset_name = ?3
             WHERE guild_id = ?1 AND preset_name = ?2",
        )
        .bind(guild_id)
        .bind(old_name)
        .bind(new_name)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn clear_reports(&self, guild_id: &str, name: &str) -> Result<(), BotErr> {
        sqlx::query("DELETE FROM reported_messages WHERE guild_id = ?1 AND preset_name = ?2")
            .bind(guild_id)
            .bind(name)
            .execute(&self.pool)
            .await?;

        sqlx::query("DELETE FROM report_logs WHERE guild_id = ?1 AND preset_name = ?2")
            .bind(guild_id)
            .bind(name)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn report_counts(&self, guild_id: &str) -> Result<Vec<(String, u64)>, BotErr> {
        let rows = sqlx::query(
            "SELECT preset_name, COUNT(*) AS count FROM reported_messages
             WHERE guild_id = ?1 GROUP BY preset_name",
        )
        .bind(guild_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|row| {
                (
                    row.get::<String, _>("preset_name"),
                    row.get::<i64, _>("count") as u64,
                )
            })
            .collect())
    }
}

#[cfg(test)]
mod tests;
