pub mod domain;
pub mod repository;
pub mod sqlite;

use std::sync::Arc;

use sqlx::sqlite::SqlitePool;

use repository::Repositories;
use sqlite::{
    SqliteCommandPermissionRepository, SqliteGuildRepository, SqlitePresetRepository,
    SqlitePunishmentRepository, SqliteUserRepository,
};

/// Build the repository bundle backed by SQLite.
pub fn build_sqlite_repositories(pool: SqlitePool) -> Repositories {
    Repositories {
        guilds: Arc::new(SqliteGuildRepository::new(pool.clone())),
        users: Arc::new(SqliteUserRepository::new(pool.clone())),
        punishments: Arc::new(SqlitePunishmentRepository::new(pool.clone())),
        permissions: Arc::new(SqliteCommandPermissionRepository::new(pool.clone())),
        presets: Arc::new(SqlitePresetRepository::new(pool)),
    }
}
