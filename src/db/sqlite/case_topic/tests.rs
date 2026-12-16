#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use crate::db::domain::{NewPunishment, PunishmentType};
use chrono::Utc;

async fn setup() -> (SqliteCaseTopicRepository, sqlx::sqlite::SqlitePool) {
    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    (SqliteCaseTopicRepository::new(pool.clone()), pool)
}

async fn add_case(pool: &sqlx::sqlite::SqlitePool, user: &str) -> i64 {
    use crate::db::repository::PunishmentRepository;
    let repo = SqlitePunishmentRepository::new(pool.clone());
    repo.add(NewPunishment {
        guild_id: "g".into(),
        user_id: user.into(),
        moderator_id: "m".into(),
        kind: PunishmentType::Warn,
        reason: "test".into(),
        created_at: Utc::now(),
        expires_at: Utc::now(),
    })
    .await
    .unwrap()
    .case
}

#[tokio::test]
async fn assign_is_idempotent_and_replaces_the_topic() {
    let (repo, pool) = setup().await;
    let case = add_case(&pool, "u1").await;

    assert_eq!(repo.topic_of("g", case).await.unwrap(), None);

    repo.assign("g", case, "raid").await.unwrap();
    assert_eq!(
        repo.topic_of("g", case).await.unwrap().as_deref(),
        Some("raid")
    );

    // Reassigning moves the case, it does not duplicate it.
    repo.assign("g", case, "spam").await.unwrap();
    assert_eq!(
        repo.topic_of("g", case).await.unwrap().as_deref(),
        Some("spam")
    );
    assert_eq!(
        repo.list_topics("g").await.unwrap(),
        vec!["spam".to_string()]
    );
}

#[tokio::test]
async fn cases_in_topic_returns_matching_cases_newest_first() {
    let (repo, pool) = setup().await;
    let first = add_case(&pool, "u1").await;
    let second = add_case(&pool, "u2").await;
    let other = add_case(&pool, "u3").await;

    repo.assign("g", first, "raid").await.unwrap();
    repo.assign("g", second, "raid").await.unwrap();
    repo.assign("g", other, "spam").await.unwrap();

    let cases = repo.cases_in_topic("g", "raid").await.unwrap();
    assert_eq!(cases.len(), 2);
    // Newest (highest case number) first.
    assert_eq!(cases[0].case, second);
    assert_eq!(cases[1].case, first);

    assert!(repo
        .cases_in_topic("g", "missing")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn cases_keep_their_undone_flag() {
    use crate::db::repository::PunishmentRepository;
    let (repo, pool) = setup().await;
    let case = add_case(&pool, "u1").await;
    repo.assign("g", case, "raid").await.unwrap();

    let punishments = SqlitePunishmentRepository::new(pool.clone());
    punishments.undo("g", case).await.unwrap();

    let cases = repo.cases_in_topic("g", "raid").await.unwrap();
    assert!(cases[0].undone);
}

#[tokio::test]
async fn topics_are_scoped_by_guild() {
    let (repo, pool) = setup().await;
    let case = add_case(&pool, "u1").await;
    repo.assign("g", case, "raid").await.unwrap();

    assert!(repo.topic_of("other", case).await.unwrap().is_none());
    assert!(repo
        .cases_in_topic("other", "raid")
        .await
        .unwrap()
        .is_empty());
    assert!(repo.list_topics("other").await.unwrap().is_empty());
}

#[tokio::test]
async fn topcasing_an_unknown_guild_creates_it() {
    let (repo, _pool) = setup().await;
    repo.assign("brand-new", 1, "raid").await.unwrap();
    assert_eq!(
        repo.list_topics("brand-new").await.unwrap(),
        vec!["raid".to_string()]
    );
}
