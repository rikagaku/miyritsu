#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use crate::db::sqlite::{connect, SqliteThreadRepository};

async fn repository() -> SqliteThreadRepository {
    let pool = connect("sqlite::memory:").await.expect("in-memory db");
    SqliteThreadRepository::new(pool)
}

fn new_thread(thread_id: &str, owner: &str, channel: &str) -> NewThread {
    NewThread {
        guild_id: "g".into(),
        channel_id: channel.into(),
        thread_id: thread_id.into(),
        name: format!("thread {thread_id}"),
        starter_message_id: Some(format!("msg-{thread_id}")),
        owner_id: owner.into(),
        tags: vec!["topcase".into()],
        created_at: Utc::now(),
    }
}

#[tokio::test]
async fn create_indexes_the_thread() {
    let repo = repository().await;
    let created = repo.create(new_thread("t1", "u1", "forum")).await.unwrap();

    assert_eq!(created.thread_id, "t1");
    assert_eq!(created.state, ThreadState::Open);
    assert_eq!(created.tags, vec!["topcase".to_string()]);
    assert_eq!(created.starter_message_id.as_deref(), Some("msg-t1"));
}

#[tokio::test]
async fn find_get_and_uniqueness() {
    let repo = repository().await;
    let created = repo.create(new_thread("t1", "u1", "forum")).await.unwrap();

    let by_thread = repo.find("g", "t1").await.unwrap().unwrap();
    assert_eq!(by_thread.id, created.id);

    let by_id = repo.get(&created.id).await.unwrap().unwrap();
    assert_eq!(by_id.thread_id, "t1");

    // The same Discord thread cannot be indexed twice in a guild.
    let err = repo
        .create(new_thread("t1", "u1", "forum"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::AlreadyExists);
}

#[tokio::test]
async fn lookups_for_unknown_threads_are_empty() {
    let repo = repository().await;
    assert_eq!(repo.find("g", "missing").await.unwrap(), None);
    assert_eq!(repo.get("missing").await.unwrap(), None);
    assert!(!repo.delete("g", "missing").await.unwrap());
}

#[tokio::test]
async fn lists_are_scoped_by_channel_and_owner() {
    let repo = repository().await;
    repo.create(new_thread("t1", "u1", "forum")).await.unwrap();
    repo.create(new_thread("t2", "u1", "other")).await.unwrap();
    repo.create(new_thread("t3", "u2", "forum")).await.unwrap();

    let in_forum = repo.list_by_channel("g", "forum").await.unwrap();
    assert_eq!(in_forum.len(), 2);

    let owned = repo.list_by_owner("g", "forum", "u1").await.unwrap();
    assert_eq!(owned.len(), 1);
    assert_eq!(owned[0].thread_id, "t1");

    assert!(repo
        .list_by_channel("other-guild", "forum")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn update_applies_only_the_given_fields() {
    let repo = repository().await;
    repo.create(new_thread("t1", "u1", "forum")).await.unwrap();

    let updated = repo
        .update(
            "g",
            "t1",
            ThreadEdit {
                name: Some("renamed".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(updated.name, "renamed");
    // Untouched fields keep their value.
    assert_eq!(updated.state, ThreadState::Open);
    assert_eq!(updated.tags, vec!["topcase".to_string()]);

    let locked = repo
        .update(
            "g",
            "t1",
            ThreadEdit {
                state: Some(ThreadState::Locked),
                tags: Some(vec!["solved".into()]),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(locked.state, ThreadState::Locked);
    assert_eq!(locked.tags, vec!["solved".to_string()]);
    assert_eq!(locked.name, "renamed");
}

#[tokio::test]
async fn update_of_an_unknown_thread_returns_none() {
    let repo = repository().await;
    assert!(repo
        .update("g", "missing", ThreadEdit::default())
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn delete_removes_the_thread() {
    let repo = repository().await;
    repo.create(new_thread("t1", "u1", "forum")).await.unwrap();

    assert!(repo.delete("g", "t1").await.unwrap());
    assert_eq!(repo.find("g", "t1").await.unwrap(), None);
    // Deleting twice reports that nothing was removed.
    assert!(!repo.delete("g", "t1").await.unwrap());
}
