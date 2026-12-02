use super::*;

#[async_trait]
impl CaseTopicRepository for SqliteCaseTopicRepository {
    async fn assign(&self, guild_id: &str, case: i64, topic: &str) -> Result<(), BotErr> {
        ensure_guild(&self.pool, guild_id).await?;

        sqlx::query(
            "INSERT INTO case_topics (guild_id, case_number, topic)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(guild_id, case_number) DO UPDATE SET topic = excluded.topic",
        )
        .bind(guild_id)
        .bind(case)
        .bind(topic)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn topic_of(&self, guild_id: &str, case: i64) -> Result<Option<String>, BotErr> {
        let row =
            sqlx::query("SELECT topic FROM case_topics WHERE guild_id = ?1 AND case_number = ?2")
                .bind(guild_id)
                .bind(case)
                .fetch_optional(&self.pool)
                .await?;

        Ok(row.map(|row| row.get("topic")))
    }

    async fn cases_in_topic(&self, guild_id: &str, topic: &str) -> Result<Vec<Punishment>, BotErr> {
        let rows = sqlx::query(
            "SELECT p.* FROM punishments p
             JOIN case_topics t
               ON t.guild_id = p.guild_id AND t.case_number = p.case_number
             WHERE p.guild_id = ?1 AND t.topic = ?2
             ORDER BY p.case_number DESC",
        )
        .bind(guild_id)
        .bind(topic)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_punishment_row).collect())
    }

    async fn list_topics(&self, guild_id: &str) -> Result<Vec<String>, BotErr> {
        let rows = sqlx::query(
            "SELECT DISTINCT topic FROM case_topics WHERE guild_id = ?1 ORDER BY topic ASC",
        )
        .bind(guild_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(|row| row.get("topic")).collect())
    }
}

/// Map a punishment row, mirroring the punishment adapter's mapping.
fn row_to_punishment_row(row: &sqlx::sqlite::SqliteRow) -> Punishment {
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

#[cfg(test)]
mod tests;
