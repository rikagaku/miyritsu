//! Persistence layer.
//!
//! # Architecture
//!
//! The layer is split in three parts so the database backend can be replaced
//! without touching business logic:
//!
//! - [`domain`] — pure types (`Punishment`, `Guild`, `AutoReportPreset`, ...).
//!   They know nothing about SQL or any driver.
//! - [`repository`] — traits describing every operation. Commands and handlers
//!   depend on these traits, never on a concrete backend.
//! - [`sqlite`] — the SQLite adapter. It is the only module that writes SQL.
//!
//! Handlers receive the repositories through [`repository::Repositories`],
//! which is stored in `BotData`.
//!
//! # Adding another backend (e.g. Postgres)
//!
//! 1. Add a module next to [`sqlite`] (e.g. `src/db/postgres.rs`) holding the
//!    connection type and one struct per repository trait.
//! 2. Implement every trait from [`repository`] for those structs. The domain
//!    types are backend-agnostic, so only the queries and row mapping change.
//! 3. Map driver errors into [`crate::handlers::error::BotErr`]; never leak a
//!    driver error type to callers.
//! 4. Add a `build_<backend>_repositories(...) -> Repositories` constructor next
//!    to [`build_sqlite_repositories`].
//! 5. Choose the backend at startup in `main` based on configuration.
//!
//! No command or handler file should need to change. If one does, the
//! abstraction leaked and should be fixed instead.

pub mod domain;
pub mod repository;
pub mod sqlite;

use std::sync::Arc;

use sqlx::sqlite::SqlitePool;

use repository::Repositories;
use sqlite::{
    SqliteCaseTopicRepository, SqliteCommandPermissionRepository, SqliteFeedbackRepository,
    SqliteGuildRepository, SqlitePresetRepository, SqlitePunishmentRepository,
    SqliteThreadRepository, SqliteUserRepository,
};

/// Build the repository bundle backed by SQLite.
pub fn build_sqlite_repositories(pool: SqlitePool) -> Repositories {
    Repositories {
        guilds: Arc::new(SqliteGuildRepository::new(pool.clone())),
        users: Arc::new(SqliteUserRepository::new(pool.clone())),
        punishments: Arc::new(SqlitePunishmentRepository::new(pool.clone())),
        permissions: Arc::new(SqliteCommandPermissionRepository::new(pool.clone())),
        presets: Arc::new(SqlitePresetRepository::new(pool.clone())),
        feedback: Arc::new(SqliteFeedbackRepository::new(pool.clone())),
        threads: Arc::new(SqliteThreadRepository::new(pool.clone())),
        case_topics: Arc::new(SqliteCaseTopicRepository::new(pool)),
    }
}
