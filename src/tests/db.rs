#![cfg(test)]
//! Integration tests for the SQLite repositories.
//!
//! Each test opens an in-memory database, so they are isolated from
//! each other and never touch a real file.

use chrono::Utc;

use crate::db::domain::{NewPunishment, PunishmentType};
use crate::db::repository::PunishmentRepository;
use crate::db::sqlite::{connect, SqlitePunishmentRepository};

async fn repository() -> SqlitePunishmentRepository {
    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    SqlitePunishmentRepository::new(pool)
}

fn new_case(user: &str, moderator: &str, guild: &str) -> NewPunishment {
    NewPunishment {
        guild_id: guild.to_string(),
        user_id: user.to_string(),
        moderator_id: moderator.to_string(),
        kind: PunishmentType::Warn,
        reason: "test".to_string(),
        created_at: Utc::now(),
        expires_at: Utc::now(),
    }
}

#[tokio::test]
async fn case_numbers_are_sequential_per_guild() {
    let repo = repository().await;

    let first = repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    let second = repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    let other_guild = repo.add(new_case("u1", "m1", "g2")).await.unwrap();

    assert_eq!(first.case, 1);
    assert_eq!(second.case, 2);
    assert_eq!(other_guild.case, 1);
}

#[tokio::test]
async fn multiple_punishments_per_user_and_guild_coexist() {
    // Regression test for the schema bug where a single case per
    // user/moderator/guild was the only thing allowed.
    let repo = repository().await;

    repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    repo.add(new_case("u1", "m1", "g1")).await.unwrap();
    repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    let cases = repo.list_by_user("g1", "u1").await.unwrap();
    assert_eq!(cases.len(), 3);
}

#[tokio::test]
async fn undo_and_edit_reason_work() {
    let repo = repository().await;
    let case = repo.add(new_case("u1", "m1", "g1")).await.unwrap();

    repo.undo("g1", case.case).await.unwrap();
    repo.edit_reason("g1", case.case, "updated").await.unwrap();

    let stored = repo.find("g1", case.case).await.unwrap().unwrap();
    assert!(stored.undone);
    assert_eq!(stored.reason, "updated");
}
