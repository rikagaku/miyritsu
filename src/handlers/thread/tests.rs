#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use async_trait::async_trait;
use std::sync::Mutex;

/// In-memory thread repository for the handler tests.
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

fn handler() -> (ThreadHandler, Arc<FakeThreads>) {
    let repository = Arc::new(FakeThreads::default());
    (ThreadHandler::new(repository.clone(), "g"), repository)
}

fn new_thread(thread_id: &str) -> NewThread {
    NewThread {
        guild_id: "g".into(),
        channel_id: "forum".into(),
        thread_id: thread_id.into(),
        name: format!("thread {thread_id}"),
        starter_message_id: Some(format!("msg-{thread_id}")),
        owner_id: "u1".into(),
        tags: vec!["topcase".into()],
        created_at: chrono::Utc::now(),
    }
}

#[test]
fn names_are_trimmed_and_bounded() {
    assert_eq!(validate_name("  hello  ").unwrap(), "hello");
    assert!(validate_name("").is_err());
    assert!(validate_name("   ").is_err());
    assert!(validate_name(&"a".repeat(MAX_NAME_LEN)).is_ok());
    assert!(validate_name(&"a".repeat(MAX_NAME_LEN + 1)).is_err());
}

#[test]
fn tags_are_trimmed_deduplicated_and_capped() {
    assert_eq!(
        validate_tags(&[" a ".into(), "a".into(), "".into(), "b".into()]).unwrap(),
        vec!["a".to_string(), "b".to_string()]
    );

    let too_many: Vec<String> = (0..MAX_TAGS + 1).map(|i| format!("t{i}")).collect();
    assert!(validate_tags(&too_many).is_err());

    let exact: Vec<String> = (0..MAX_TAGS).map(|i| format!("t{i}")).collect();
    assert!(validate_tags(&exact).is_ok());
}

#[test]
fn only_open_threads_accept_messages() {
    assert!(accepts_messages(ThreadState::Open));
    assert!(!accepts_messages(ThreadState::Locked));
    assert!(!accepts_messages(ThreadState::Archived));
}

#[tokio::test]
async fn create_normalizes_name_and_tags() {
    let (handler, repository) = handler();
    let mut thread = new_thread("t1");
    thread.name = "  spaced  ".into();
    thread.tags = vec![" a ".into(), "a".into()];

    let created = handler.create(thread).await.unwrap();

    assert_eq!(created.name, "spaced");
    assert_eq!(created.tags, vec!["a".to_string()]);
    assert_eq!(
        repository
            .list_by_channel("g", "forum")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn create_rejects_invalid_names() {
    let (handler, repository) = handler();
    let mut thread = new_thread("t1");
    thread.name = "   ".into();

    assert!(handler.create(thread).await.is_err());
    assert!(repository
        .list_by_channel("g", "forum")
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn update_rename_and_state_go_through_validation() {
    let (handler, _) = handler();
    handler.create(new_thread("t1")).await.unwrap();

    let renamed = handler.rename("t1", "  nicer  ").await.unwrap().unwrap();
    assert_eq!(renamed.name, "nicer");

    let locked = handler
        .set_state("t1", ThreadState::Locked)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(locked.state, ThreadState::Locked);
    assert!(!accepts_messages(locked.state));
}

#[tokio::test]
async fn update_rejects_an_invalid_rename() {
    let (handler, _) = handler();
    handler.create(new_thread("t1")).await.unwrap();

    assert!(handler.rename("t1", "").await.is_err());
}

#[tokio::test]
async fn update_of_an_unknown_thread_is_none() {
    let (handler, _) = handler();
    assert!(handler.rename("missing", "x").await.unwrap().is_none());
}

#[tokio::test]
async fn lists_and_delete_are_scoped_to_the_handler_guild() {
    let (handler, _) = handler();
    handler.create(new_thread("t1")).await.unwrap();
    handler.create(new_thread("t2")).await.unwrap();

    assert_eq!(handler.list_by_channel("forum").await.unwrap().len(), 2);
    assert_eq!(handler.list_by_owner("forum", "u1").await.unwrap().len(), 2);
    assert_eq!(handler.list_by_owner("forum", "u2").await.unwrap().len(), 0);

    assert!(handler.delete("t1").await.unwrap());
    assert!(handler.find("t1").await.unwrap().is_none());
    assert!(!handler.delete("t1").await.unwrap());
}
