#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use crate::db::domain::ThreadState;
use async_trait::async_trait;
use chrono::Utc;
use std::sync::Mutex;

/// In-memory thread repository for the request tests.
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
        edit: crate::db::domain::ThreadEdit,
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

fn handler() -> RequestHandler {
    RequestHandler::new(Arc::new(FakeThreads::default()), "g")
}

fn new_thread(thread_id: &str) -> NewThread {
    NewThread {
        guild_id: "g".into(),
        channel_id: "forum".into(),
        thread_id: thread_id.into(),
        name: "placeholder".into(),
        starter_message_id: None,
        owner_id: "u1".into(),
        tags: vec![],
        created_at: Utc::now(),
    }
}

#[test]
fn subjects_are_trimmed_and_bounded() {
    assert_eq!(validate_subject("  help me  ").unwrap(), "help me");
    assert!(validate_subject("").is_err());
    assert!(validate_subject("   ").is_err());
    assert!(validate_subject(&"a".repeat(101)).is_err());
}

#[test]
fn a_member_holds_one_ticket_at_a_time() {
    assert!(can_open_ticket(0));
    assert!(!can_open_ticket(1));
    assert!(!can_open_ticket(2));
}

#[test]
fn vote_score_and_approval() {
    let up = VoteTally { up: 5, down: 2 };
    assert_eq!(up.score(), 3);
    assert!(up.approved());

    let tie = VoteTally { up: 2, down: 2 };
    assert_eq!(tie.score(), 0);
    assert!(!tie.approved());

    let down = VoteTally { up: 1, down: 3 };
    assert!(!down.approved());
    assert_eq!(VoteTally::default().score(), 0);
}

#[test]
fn tally_counts_only_the_vote_reactions() {
    let reactions = vec![
        (VOTE_UP.to_string(), 5),
        (VOTE_DOWN.to_string(), 2),
        ("⭐".to_string(), 9),
    ];
    let tally = VoteTally::from_reactions(&reactions);
    assert_eq!(tally, VoteTally { up: 5, down: 2 });
    assert_eq!(tally.score(), 3);

    assert_eq!(VoteTally::from_reactions(&[]), VoteTally::default());
}

#[tokio::test]
async fn opening_a_ticket_tags_the_thread() {
    let handler = handler();
    let opened = handler
        .open_ticket("forum", "u1", "  need help  ", new_thread("t1"), 0)
        .await
        .unwrap();

    assert_eq!(opened.name, "need help");
    assert_eq!(opened.tags, vec!["ticket".to_string()]);
    assert_eq!(opened.owner_id, "u1");
}

#[tokio::test]
async fn a_second_ticket_is_blocked() {
    let handler = handler();
    let err = handler
        .open_ticket("forum", "u1", "again", new_thread("t2"), 1)
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::BlockedAction);
}

#[tokio::test]
async fn opening_rejects_an_invalid_subject() {
    let handler = handler();
    assert!(handler
        .open_ticket("forum", "u1", "  ", new_thread("t1"), 0)
        .await
        .is_err());
}

#[tokio::test]
async fn suggestions_are_tagged_and_rendered() {
    let handler = handler();
    let opened = handler
        .open_suggestion("forum", "u1", "add dark mode", new_thread("s1"))
        .await
        .unwrap();

    assert_eq!(opened.tags, vec!["suggestion".to_string()]);

    let body = render_suggestion("u1", "add dark mode", "it would help at night");
    assert!(body.contains("add dark mode"));
    assert!(body.contains("it would help at night"));
    assert!(body.contains("<@u1>"));
}

#[tokio::test]
async fn open_tickets_counts_only_tickets() {
    let handler = handler();
    handler
        .open_ticket("forum", "u1", "ticket", new_thread("t1"), 0)
        .await
        .unwrap();
    handler
        .open_suggestion("forum", "u1", "idea", new_thread("s1"))
        .await
        .unwrap();

    let tickets = handler.open_tickets("forum", "u1").await.unwrap();
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].thread_id, "t1");
}
