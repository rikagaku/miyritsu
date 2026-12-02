use super::*;

fn row_to_thread(row: &sqlx::sqlite::SqliteRow) -> ThreadRecord {
    let tags: String = row.get("tags");
    ThreadRecord {
        id: row.get("id"),
        guild_id: row.get("guild_id"),
        channel_id: row.get("channel_id"),
        thread_id: row.get("thread_id"),
        name: row.get("name"),
        starter_message_id: row.get("starter_message_id"),
        owner_id: row.get("owner_id"),
        state: row
            .get::<String, _>("state")
            .parse()
            .unwrap_or(ThreadState::Open),
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        created_at: from_millis(row.get("created_at")),
    }
}

fn tags_to_json(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".into())
}

#[async_trait]
impl ThreadRepository for SqliteThreadRepository {
    async fn create(&self, thread: NewThread) -> Result<ThreadRecord, BotErr> {
        ensure_guild(&self.pool, &thread.guild_id).await?;

        let id = uuid::Uuid::new_v4().to_string();

        sqlx::query(
            "INSERT INTO threads
                (id, guild_id, channel_id, thread_id, name, starter_message_id,
                 owner_id, state, tags, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(&id)
        .bind(&thread.guild_id)
        .bind(&thread.channel_id)
        .bind(&thread.thread_id)
        .bind(&thread.name)
        .bind(&thread.starter_message_id)
        .bind(&thread.owner_id)
        .bind(ThreadState::Open.to_string())
        .bind(tags_to_json(&thread.tags))
        .bind(to_millis(thread.created_at))
        .execute(&self.pool)
        .await
        .map_err(|err| {
            // UNIQUE (guild_id, thread_id): the same thread is indexed once.
            if is_unique_violation(&err) {
                BotErr::user(
                    format!("thread `{}` is already indexed", thread.thread_id),
                    ErrorKind::AlreadyExists,
                )
            } else {
                err.into()
            }
        })?;

        Ok(ThreadRecord {
            id,
            guild_id: thread.guild_id,
            channel_id: thread.channel_id,
            thread_id: thread.thread_id,
            name: thread.name,
            starter_message_id: thread.starter_message_id,
            owner_id: thread.owner_id,
            state: ThreadState::Open,
            tags: thread.tags,
            created_at: thread.created_at,
        })
    }

    async fn find(&self, guild_id: &str, thread_id: &str) -> Result<Option<ThreadRecord>, BotErr> {
        let row = sqlx::query("SELECT * FROM threads WHERE guild_id = ?1 AND thread_id = ?2")
            .bind(guild_id)
            .bind(thread_id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.as_ref().map(row_to_thread))
    }

    async fn get(&self, id: &str) -> Result<Option<ThreadRecord>, BotErr> {
        let row = sqlx::query("SELECT * FROM threads WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.as_ref().map(row_to_thread))
    }

    async fn list_by_channel(
        &self,
        guild_id: &str,
        channel_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        let rows = sqlx::query(
            "SELECT * FROM threads
             WHERE guild_id = ?1 AND channel_id = ?2
             ORDER BY created_at ASC",
        )
        .bind(guild_id)
        .bind(channel_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_thread).collect())
    }

    async fn list_by_owner(
        &self,
        guild_id: &str,
        channel_id: &str,
        owner_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        let rows = sqlx::query(
            "SELECT * FROM threads
             WHERE guild_id = ?1 AND channel_id = ?2 AND owner_id = ?3
             ORDER BY created_at ASC",
        )
        .bind(guild_id)
        .bind(channel_id)
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows.iter().map(row_to_thread).collect())
    }

    async fn update(
        &self,
        guild_id: &str,
        thread_id: &str,
        edit: ThreadEdit,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        let Some(current) = self.find(guild_id, thread_id).await? else {
            return Ok(None);
        };

        let name = edit.name.unwrap_or(current.name);
        let state = edit.state.unwrap_or(current.state);
        let tags = edit.tags.unwrap_or(current.tags);

        sqlx::query(
            "UPDATE threads SET name = ?3, state = ?4, tags = ?5
             WHERE guild_id = ?1 AND thread_id = ?2",
        )
        .bind(guild_id)
        .bind(thread_id)
        .bind(&name)
        .bind(state.to_string())
        .bind(tags_to_json(&tags))
        .execute(&self.pool)
        .await?;

        self.find(guild_id, thread_id).await
    }

    async fn delete(&self, guild_id: &str, thread_id: &str) -> Result<bool, BotErr> {
        let result = sqlx::query("DELETE FROM threads WHERE guild_id = ?1 AND thread_id = ?2")
            .bind(guild_id)
            .bind(thread_id)
            .execute(&self.pool)
            .await?;

        Ok(result.rows_affected() > 0)
    }
}

/// Whether a SQL error is a UNIQUE constraint violation.
fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(
        err,
        sqlx::Error::Database(db) if db.is_unique_violation()
    )
}

#[cfg(test)]
mod tests;
