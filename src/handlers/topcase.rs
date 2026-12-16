//! Topcases (#47): one forum thread per moderation topic.
//!
//! A topcase groups the cases of a topic (e.g. `raid`) under a single forum
//! thread, so staff can read the whole history of that topic in one place.
//! It builds on the thread layer from #50.
//!
//! Rendering is a pure function so the digest is tested without Discord.

use std::sync::Arc;

use crate::db::domain::{NewThread, Punishment, ThreadRecord, ThreadState, Topcase};
use crate::db::repository::{CaseTopicRepository, ThreadRepository};
use crate::handlers::error::{BotErr, ErrorKind};
use crate::handlers::thread::{validate_name, validate_tags, ThreadHandler};

/// Longest topic slug accepted.
pub const MAX_TOPIC_LEN: usize = 32;

/// Validate a topic slug: lowercase letters, digits and dashes.
///
/// Keeping the slug strict means it is safe as a forum tag and stable as a
/// grouping key.
pub fn validate_topic(topic: &str) -> Result<String, BotErr> {
    let topic = topic.trim();

    if topic.is_empty() {
        return Err(BotErr::user(
            t!("error.topcase.topic_required").to_string(),
            ErrorKind::EmptyValue,
        ));
    }

    if topic.chars().count() > MAX_TOPIC_LEN {
        return Err(BotErr::user(
            t!("error.topcase.topic_length", max = MAX_TOPIC_LEN).to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    if !topic
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(BotErr::user(
            t!("error.topcase.topic_charset").to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    Ok(topic.to_string())
}

/// Render a topic's cases as a readable digest.
///
/// Newest case first, matching the order the repository returns. An empty
/// topic renders an explicit placeholder rather than a blank body.
pub fn render_digest(topic: &str, cases: &[Punishment]) -> String {
    if cases.is_empty() {
        return t!("topcase.digest.empty", topic = topic).to_string();
    }

    let mut body = t!("topcase.digest.header", topic = topic, count = cases.len()).to_string();
    for punishment in cases {
        body.push_str(&t!(
            "topcase.digest.entry",
            case = punishment.case,
            kind = punishment.kind,
            user = punishment.user_id,
            moderator = punishment.moderator_id,
            reason = punishment.reason
        ));
        body.push('\n');
    }
    body
}

/// Manages topcases: threads keyed by topic.
pub struct TopcaseHandler {
    threads: Arc<dyn ThreadRepository>,
    topics: Arc<dyn CaseTopicRepository>,
    guild_id: String,
}

impl TopcaseHandler {
    pub fn new(
        threads: Arc<dyn ThreadRepository>,
        topics: Arc<dyn CaseTopicRepository>,
        guild_id: impl Into<String>,
    ) -> Self {
        Self {
            threads,
            topics,
            guild_id: guild_id.into(),
        }
    }

    /// The thread-backed handler used for thread validation and edits.
    fn thread_handler(&self) -> ThreadHandler {
        ThreadHandler::new(self.threads.clone(), self.guild_id.clone())
    }

    /// Open a topcase: index its thread and tag it with the topic.
    ///
    /// Fails when a topcase for the topic already exists, so a topic maps to
    /// exactly one thread.
    pub async fn open(
        &self,
        channel_id: &str,
        topic: &str,
        thread: NewThread,
    ) -> Result<Topcase, BotErr> {
        let topic = validate_topic(topic)?;

        if self.find_thread(channel_id, &topic).await?.is_some() {
            return Err(BotErr::user(
                t!("error.topcase.already_exists", topic = topic).to_string(),
                ErrorKind::AlreadyExists,
            ));
        }

        // The topic is always a tag, so the thread is findable by topic even
        // if the title changes.
        let mut tags = thread.tags.clone();
        tags.push(topic.clone());

        let indexed = self
            .thread_handler()
            .create(NewThread { tags, ..thread })
            .await?;

        Ok(Topcase {
            thread: indexed,
            cases: Vec::new(),
        })
    }

    /// Attach a case to a topic.
    pub async fn assign_case(&self, case: i64, topic: &str) -> Result<(), BotErr> {
        let topic = validate_topic(topic)?;
        self.topics.assign(&self.guild_id, case, &topic).await
    }

    /// Build the current view of a topic: its thread and its cases.
    pub async fn view(&self, channel_id: &str, topic: &str) -> Result<Option<Topcase>, BotErr> {
        let topic = validate_topic(topic)?;

        let Some(thread) = self.find_thread(channel_id, &topic).await? else {
            return Ok(None);
        };

        let cases = self.topics.cases_in_topic(&self.guild_id, &topic).await?;

        Ok(Some(Topcase { thread, cases }))
    }

    /// Archive a topcase's thread.
    pub async fn archive(&self, channel_id: &str, topic: &str) -> Result<Option<Topcase>, BotErr> {
        self.set_state(channel_id, topic, ThreadState::Archived)
            .await
    }

    /// Lock a topcase's thread so it stops accepting messages.
    pub async fn lock(&self, channel_id: &str, topic: &str) -> Result<Option<Topcase>, BotErr> {
        self.set_state(channel_id, topic, ThreadState::Locked).await
    }

    async fn set_state(
        &self,
        channel_id: &str,
        topic: &str,
        state: ThreadState,
    ) -> Result<Option<Topcase>, BotErr> {
        let Some(current) = self.view(channel_id, topic).await? else {
            return Ok(None);
        };

        let updated = self
            .thread_handler()
            .set_state(&current.thread.thread_id, state)
            .await?
            .ok_or_else(|| BotErr::internal("topcase thread vanished", ErrorKind::NotFound))?;

        Ok(Some(Topcase {
            thread: updated,
            cases: current.cases,
        }))
    }

    /// Every topic that currently has cases, alphabetically.
    pub async fn list_topics(&self) -> Result<Vec<String>, BotErr> {
        self.topics.list_topics(&self.guild_id).await
    }

    /// Rename a topcase's thread, validating the new title.
    pub async fn rename(
        &self,
        channel_id: &str,
        topic: &str,
        name: &str,
    ) -> Result<Option<Topcase>, BotErr> {
        let Some(current) = self.view(channel_id, topic).await? else {
            return Ok(None);
        };

        // Validate through the thread layer so both commands share one rule.
        validate_name(name)?;
        let _ = validate_tags(&current.thread.tags)?;

        let updated = self
            .thread_handler()
            .rename(&current.thread.thread_id, name)
            .await?
            .ok_or_else(|| BotErr::internal("topcase thread vanished", ErrorKind::NotFound))?;

        Ok(Some(Topcase {
            thread: updated,
            cases: current.cases,
        }))
    }

    /// The thread whose tags contain `topic`, if any.
    async fn find_thread(
        &self,
        channel_id: &str,
        topic: &str,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        let threads = self
            .threads
            .list_by_channel(&self.guild_id, channel_id)
            .await?;

        Ok(threads
            .into_iter()
            .find(|thread| thread.tags.iter().any(|tag| tag == topic)))
    }
}

#[cfg(test)]
mod tests;
