//! Forum thread management (#50).
//!
//! The Discord API owns the thread itself; this handler owns the local index
//! and the business rules around it. Validation is pure so the rules are
//! tested without a gateway.
//!
//! It is the base #47 (topcases) builds on: a topcase is a forum thread whose
//! local record links it to a topic and its cases.

#![allow(dead_code)] // consumed by the topcases command (#47)

use std::sync::Arc;

use crate::db::domain::{NewThread, ThreadEdit, ThreadRecord, ThreadState};
use crate::db::repository::ThreadRepository;
use crate::handlers::error::{BotErr, ErrorKind};

/// Longest thread name Discord accepts.
pub const MAX_NAME_LEN: usize = 100;
/// Most tags a forum supports per thread.
pub const MAX_TAGS: usize = 5;

/// Validate a thread name: non-empty and within Discord's limit.
pub fn validate_name(name: &str) -> Result<String, BotErr> {
    let trimmed = name.trim();

    if trimmed.is_empty() {
        return Err(BotErr::user(
            t!("error.thread.name_required").to_string(),
            ErrorKind::EmptyValue,
        ));
    }

    if trimmed.chars().count() > MAX_NAME_LEN {
        return Err(BotErr::user(
            t!("error.thread.name_length", max = MAX_NAME_LEN).to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    Ok(trimmed.to_string())
}

/// Validate and normalize thread tags.
///
/// Trims each tag, drops blanks and duplicates, and enforces the forum cap.
pub fn validate_tags(tags: &[String]) -> Result<Vec<String>, BotErr> {
    let mut clean: Vec<String> = Vec::new();

    for tag in tags {
        let tag = tag.trim().to_string();
        if tag.is_empty() || clean.iter().any(|existing| existing == &tag) {
            continue;
        }
        clean.push(tag);
    }

    if clean.len() > MAX_TAGS {
        return Err(BotErr::user(
            t!("error.thread.tag_count", max = MAX_TAGS).to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    Ok(clean)
}

/// Whether a thread in this state still accepts messages.
pub fn accepts_messages(state: ThreadState) -> bool {
    matches!(state, ThreadState::Open)
}

/// Manages the local index of forum threads.
pub struct ThreadHandler {
    repository: Arc<dyn ThreadRepository>,
    guild_id: String,
}

impl ThreadHandler {
    pub fn new(repository: Arc<dyn ThreadRepository>, guild_id: impl Into<String>) -> Self {
        Self {
            repository,
            guild_id: guild_id.into(),
        }
    }

    /// Index a thread that was just created on Discord.
    pub async fn create(&self, thread: NewThread) -> Result<ThreadRecord, BotErr> {
        let name = validate_name(&thread.name)?;
        let tags = validate_tags(&thread.tags)?;

        self.repository
            .create(NewThread {
                name,
                tags,
                ..thread
            })
            .await
    }

    /// A thread by its Discord thread id.
    pub async fn find(&self, thread_id: &str) -> Result<Option<ThreadRecord>, BotErr> {
        self.repository.find(&self.guild_id, thread_id).await
    }

    /// Every indexed thread in a forum channel.
    pub async fn list_by_channel(&self, channel_id: &str) -> Result<Vec<ThreadRecord>, BotErr> {
        self.repository
            .list_by_channel(&self.guild_id, channel_id)
            .await
    }

    /// Every thread a user opened in a forum channel.
    pub async fn list_by_owner(
        &self,
        channel_id: &str,
        owner_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        self.repository
            .list_by_owner(&self.guild_id, channel_id, owner_id)
            .await
    }

    /// Apply an edit, validating the fields that are present.
    pub async fn update(
        &self,
        thread_id: &str,
        edit: ThreadEdit,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        let edit = ThreadEdit {
            name: match edit.name {
                Some(name) => Some(validate_name(&name)?),
                None => None,
            },
            tags: match edit.tags {
                Some(tags) => Some(validate_tags(&tags)?),
                None => None,
            },
            state: edit.state,
        };

        self.repository
            .update(&self.guild_id, thread_id, edit)
            .await
    }

    /// Rename a thread.
    pub async fn rename(
        &self,
        thread_id: &str,
        name: &str,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        self.update(
            thread_id,
            ThreadEdit {
                name: Some(name.to_string()),
                ..Default::default()
            },
        )
        .await
    }

    /// Change a thread's lifecycle state.
    pub async fn set_state(
        &self,
        thread_id: &str,
        state: ThreadState,
    ) -> Result<Option<ThreadRecord>, BotErr> {
        self.update(
            thread_id,
            ThreadEdit {
                state: Some(state),
                ..Default::default()
            },
        )
        .await
    }

    /// Remove a thread from the index. Returns whether it existed.
    pub async fn delete(&self, thread_id: &str) -> Result<bool, BotErr> {
        self.repository.delete(&self.guild_id, thread_id).await
    }
}

#[cfg(test)]
mod tests;
