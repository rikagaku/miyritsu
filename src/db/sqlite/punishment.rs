use super::*;

fn row_to_punishment(row: &sqlx::sqlite::SqliteRow) -> Punishment {
    Punishment {
        case: row.get("case_number"),
        guild_id: row.get("guild_id"),
        user_id: row.get("user_id"),
        moderator_id: row.get("moderator_id"),
        kind: kind_from_str(&row.get::<String, _>("kind")),
        reason: row.get("reason"),
        created_at: from_millis(row.get("created_at")),
        expires_at: from_millis(row.get("expires_at")),
        undone: row.get::<i64, _>("undone") != 0,
    }
}

#[async_trait]
impl PunishmentRepository for SqlitePunishmentRepository {
    async fn add(&self, punishment: NewPunishment) -> Result<Punishment, BotErr> {
        // Ensure the guild exists so the foreign key holds.
        sqlx::query("INSERT OR IGNORE INTO guilds (id, name) VALUES (?1, '')")
            .bind(&punishment.guild_id)
            .execute(&self.pool)
            .await?;

        let mut tx = self.pool.begin().await?;

        // Atomic case allocation: the aggregated MAX runs inside the write
        // transaction, so concurrent inserts cannot take the same number.
        let next_case: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(case_number), 0) + 1 FROM punishments WHERE guild_id = ?1",
        )
        .bind(&punishment.guild_id)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO punishments
                (case_number, guild_id, user_id, moderator_id, kind, reason, created_at, expires_at, undone)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
        )
        .bind(next_case)
        .bind(&punishment.guild_id)
        .bind(&punishment.user_id)
        .bind(&punishment.moderator_id)
        .bind(punishment.kind.to_string())
        .bind(&punishment.reason)
        .bind(to_millis(punishment.created_at))
        .bind(to_millis(punishment.expires_at))
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(Punishment {
            case: next_case,
            guild_id: punishment.guild_id,
            user_id: punishment.user_id,
            moderator_id: punishment.moderator_id,
            kind: punishment.kind,
            reason: punishment.reason,
            created_at: punishment.created_at,
            expires_at: punishment.expires_at,
            undone: false,
        })
    }

    async fn find(&self, guild_id: &str, case: i64) -> Result<Option<Punishment>, BotErr> {
        let row = sqlx::query("SELECT * FROM punishments WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.as_ref().map(row_to_punishment))
    }

    async fn list_by_user(&self, guild_id: &str, user_id: &str) -> Result<Vec<Punishment>, BotErr> {
        let rows = sqlx::query(
            "SELECT * FROM punishments WHERE guild_id = ?1 AND user_id = ?2 ORDER BY case_number ASC",
        )
        .bind(guild_id)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_punishment).collect())
    }

    async fn list_by_guild(&self, guild_id: &str) -> Result<Vec<Punishment>, BotErr> {
        let rows =
            sqlx::query("SELECT * FROM punishments WHERE guild_id = ?1 ORDER BY case_number ASC")
                .bind(guild_id)
                .fetch_all(&self.pool)
                .await?;

        Ok(rows.iter().map(row_to_punishment).collect())
    }

    async fn undo(&self, guild_id: &str, case: i64) -> Result<(), BotErr> {
        sqlx::query("UPDATE punishments SET undone = 1 WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn edit_reason(&self, guild_id: &str, case: i64, reason: &str) -> Result<(), BotErr> {
        sqlx::query("UPDATE punishments SET reason = ?3 WHERE guild_id = ?1 AND case_number = ?2")
            .bind(guild_id)
            .bind(case)
            .bind(reason)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn set_case_message(&self, message: CaseMessage) -> Result<(), BotErr> {
        ensure_guild(&self.pool, &message.guild_id).await?;

        sqlx::query(
            "INSERT INTO case_messages (guild_id, case_number, channel_id, message_id)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(guild_id, case_number) DO UPDATE SET
                 channel_id = excluded.channel_id,
                 message_id = excluded.message_id",
        )
        .bind(&message.guild_id)
        .bind(message.case)
        .bind(&message.channel_id)
        .bind(&message.message_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn case_message(&self, guild_id: &str, case: i64) -> Result<Option<CaseMessage>, BotErr> {
        let row = sqlx::query(
            "SELECT guild_id, case_number, channel_id, message_id
             FROM case_messages WHERE guild_id = ?1 AND case_number = ?2",
        )
        .bind(guild_id)
        .bind(case)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| CaseMessage {
            guild_id: row.get("guild_id"),
            case: row.get("case_number"),
            channel_id: row.get("channel_id"),
            message_id: row.get("message_id"),
        }))
    }
}
