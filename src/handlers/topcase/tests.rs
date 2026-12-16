#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use crate::db::domain::{NewThread, PunishmentType, ThreadEdit};
use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use std::sync::Mutex;

/// In-memory thread repository for the topcase tests.
#[derive(Default)]
struct FakeThreads {
    stored: Mutex<Vec<ThreadRecord>>,
}

#[async_trait]
impl ThreadRepository for FakeThreads {
    async fn create(&self, thread: NewThread) -> Result<ThreadRecord, BotErr> {
        let record = ThreadRecord {
            id: format!("id-{}", thread.thread_id),
            guild_id: thread.guild_id,
            channel_id: thread.channel_id,
            thread_id: thread.thread_id,
            name: thread.name,
            starter_message_id: thread.starter_message_id,
            owner_id: thread.owner_id,
            state: ThreadState::Open,
            tags: thread.tags,
            created_at: thread.created_at,
        };
        self.stored.lock().unwrap().push(record.clone());
        Ok(record)
    }

    async fn find(&self, guild_id: &str, thread_id: &str) -> Result<Option<ThreadRecord>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|t| t.guild_id == guild_id && t.thread_id == thread_id)
            .cloned())
    }

    async fn get(&self, id: &str) -> Result<Option<ThreadRecord>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|t| t.id == id)
            .cloned())
    }

    async fn list_by_channel(
        &self,
        guild_id: &str,
        channel_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .filter(|t| t.guild_id == guild_id && t.channel_id == channel_id)
            .cloned()
            .collect())
    }

    async fn list_by_owner(
        &self,
        guild_id: &str,
        channel_id: &str,
        owner_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .filter(|t| {
                t.guild_id == guild_id && t.channel_id == channel_id && t.owner_id == owner_id
            })
            .cloned()
            .collect())
    }

    async fn update(
        &self,
        guild_id: &str,
        thread_id: &str,
        edit: ThreadEdit,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        let mut stored = self.stored.lock().unwrap();
        let Some(record) = stored
            .iter_mut()
            .find(|t| t.guild_id == guild_id && t.thread_id == thread_id)
        else {
            return Ok(None);
        };

        if let Some(name) = edit.name {
            record.name = name;
        }
        if let Some(state) = edit.state {
            record.state = state;
        }
        if let Some(tags) = edit.tags {
            record.tags = tags;
        }

        Ok(Some(record.clone()))
    }

    async fn delete(&self, guild_id: &str, thread_id: &str) -> Result<bool, BotErr> {
        let mut stored = self.stored.lock().unwrap();
        let before = stored.len();
        stored.retain(|t| !(t.guild_id == guild_id && t.thread_id == thread_id));
        Ok(stored.len() != before)
    }
}

/// In-memory case -> topic repository for the topcase tests.
#[derive(Default)]
struct FakeTopics {
    cases: Mutex<Vec<Punishment>>,
    assigned: Mutex<Vec<(i64, String)>>,
}

impl FakeTopics {
    fn with_cases(cases: Vec<Punishment>) -> Self {
        Self {
            cases: Mutex::new(cases),
            assigned: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl CaseTopicRepository for FakeTopics {
    async fn assign(&self, _guild_id: &str, case: i64, topic: &str) -> Result<(), BotErr> {
        self.assigned
            .lock()
            .unwrap()
            .push((case, topic.to_string()));
        Ok(())
    }

    async fn topic_of(&self, _guild_id: &str, case: i64) -> Result<Option<String>, BotErr> {
        Ok(self
            .assigned
            .lock()
            .unwrap()
            .iter()
            .find(|(c, _)| *c == case)
            .map(|(_, topic)| topic.clone()))
    }

    async fn cases_in_topic(
        &self,
        _guild_id: &str,
        topic: &str,
    ) -> Result<Vec<Punishment>, BotErr> {
        // The fixture cases carry their topic in the reason field.
        Ok(self
            .cases
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.reason == topic)
            .cloned()
            .collect())
    }

    async fn list_topics(&self, _guild_id: &str) -> Result<Vec<String>, BotErr> {
        let mut topics: Vec<String> = self
            .cases
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.reason.clone())
            .collect();
        topics.sort();
        topics.dedup();
        Ok(topics)
    }
}

fn handler(topics: FakeTopics) -> TopcaseHandler {
    TopcaseHandler::new(Arc::new(FakeThreads::default()), Arc::new(topics), "g")
}

fn new_thread(thread_id: &str) -> NewThread {
    NewThread {
        guild_id: "g".into(),
        channel_id: "forum".into(),
        thread_id: thread_id.into(),
        name: "Raid history".into(),
        starter_message_id: Some("msg".into()),
        owner_id: "u1".into(),
        tags: vec![],
        created_at: Utc::now(),
    }
}

fn punishment(case: i64, topic: &str) -> Punishment {
    let now = Utc.timestamp_millis_opt(0).single().unwrap();
    Punishment {
        case,
        guild_id: "g".into(),
        user_id: "u".into(),
        moderator_id: "m".into(),
        kind: PunishmentType::Ban,
        reason: topic.into(),
        created_at: now,
        expires_at: now,
        undone: false,
    }
}

#[test]
fn topics_accept_lowercase_digits_and_dashes() {
    assert_eq!(validate_topic(" raid-2024 ").unwrap(), "raid-2024");
    assert!(validate_topic("raid").is_ok());
}

#[test]
fn topics_accept_exactly_the_maximum_length() {
    // The boundary is `>` MAX, so a slug of exactly MAX is valid.
    assert!(validate_topic(&"a".repeat(MAX_TOPIC_LEN)).is_ok());
    assert!(validate_topic(&"a".repeat(MAX_TOPIC_LEN + 1)).is_err());
}

#[test]
fn topics_reject_bad_slugs() {
    assert!(validate_topic("").is_err());
    assert!(validate_topic("Raid").is_err());
    assert!(validate_topic("with space").is_err());
    assert!(validate_topic("under_score").is_err());
    assert!(validate_topic(&"a".repeat(MAX_TOPIC_LEN + 1)).is_err());
}

#[test]
fn digest_of_an_empty_topic_says_so() {
    let digest = render_digest("raid", &[]);
    assert!(digest.contains("raid"));
}

#[test]
fn digest_lists_every_case() {
    let digest = render_digest("raid", &[punishment(2, "raid"), punishment(1, "raid")]);
    assert!(digest.contains("#2"));
    assert!(digest.contains("#1"));
    assert!(digest.contains("ban"));
}

#[tokio::test]
async fn open_tags_the_thread_with_the_topic() {
    let handler = handler(FakeTopics::default());
    let topcase = handler
        .open("forum", "raid", new_thread("t1"))
        .await
        .unwrap();

    assert_eq!(topcase.thread.tags, vec!["raid".to_string()]);
    assert_eq!(topcase.cases.len(), 0);
    assert_eq!(topcase.thread.state, ThreadState::Open);
}

#[tokio::test]
async fn open_rejects_a_duplicate_topic() {
    let handler = handler(FakeTopics::default());
    handler
        .open("forum", "raid", new_thread("t1"))
        .await
        .unwrap();

    let err = handler
        .open("forum", "raid", new_thread("t2"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::AlreadyExists);
}

#[tokio::test]
async fn open_rejects_an_invalid_topic() {
    let handler = handler(FakeTopics::default());
    assert!(handler
        .open("forum", "Bad Topic", new_thread("t1"))
        .await
        .is_err());
}

#[tokio::test]
async fn view_collects_the_thread_and_its_cases() {
    let handler = handler(FakeTopics::with_cases(vec![
        punishment(2, "raid"),
        punishment(1, "raid"),
        punishment(3, "spam"),
    ]));
    handler
        .open("forum", "raid", new_thread("t1"))
        .await
        .unwrap();

    let view = handler.view("forum", "raid").await.unwrap().unwrap();
    assert_eq!(view.thread.thread_id, "t1");
    assert_eq!(view.cases.len(), 2);

    assert!(handler.view("forum", "missing").await.unwrap().is_none());
}

#[tokio::test]
async fn archive_and_lock_change_the_thread_state() {
    let handler = handler(FakeTopics::default());
    handler
        .open("forum", "raid", new_thread("t1"))
        .await
        .unwrap();

    let locked = handler.lock("forum", "raid").await.unwrap().unwrap();
    assert_eq!(locked.thread.state, ThreadState::Locked);

    let archived = handler.archive("forum", "raid").await.unwrap().unwrap();
    assert_eq!(archived.thread.state, ThreadState::Archived);

    assert!(handler.archive("forum", "missing").await.unwrap().is_none());
}

#[tokio::test]
async fn rename_validates_the_title() {
    let handler = handler(FakeTopics::default());
    handler
        .open("forum", "raid", new_thread("t1"))
        .await
        .unwrap();

    let renamed = handler
        .rename("forum", "raid", "  New title  ")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(renamed.thread.name, "New title");

    assert!(handler.rename("forum", "raid", "   ").await.is_err());
    assert!(handler
        .rename("forum", "missing", "x")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn assigning_and_listing_topics() {
    let handler = handler(FakeTopics::with_cases(vec![
        punishment(1, "raid"),
        punishment(2, "spam"),
    ]));

    handler.assign_case(3, "raid").await.unwrap();
    assert!(handler.assign_case(4, "BAD").await.is_err());

    // topics come from the cases that exist, sorted and deduplicated.
    let topics = handler.list_topics().await.unwrap();
    assert_eq!(topics, vec!["raid".to_string(), "spam".to_string()]);
}
