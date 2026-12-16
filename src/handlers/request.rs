//! Staff tickets and community suggestions (#27).
//!
//! Both are threads, so they reuse the thread layer from #50:
//!
//! - a **ticket** is a private thread between a member and the staff;
//! - a **suggestion** is a public thread that collects votes.
//!
//! The rules (when a member may open a ticket, how a suggestion is rendered)
//! are pure so they are tested without a gateway.

use std::sync::Arc;

use crate::db::domain::{NewThread, ThreadRecord};
use crate::db::repository::ThreadRepository;
use crate::handlers::error::{BotErr, ErrorKind};
use crate::handlers::thread::{validate_name, ThreadHandler};

/// Emoji used to vote a suggestion up.
pub const VOTE_UP: &str = "👍";
/// Emoji used to vote a suggestion down.
pub const VOTE_DOWN: &str = "👎";
/// Most open tickets one member may hold at a time.
pub const MAX_OPEN_TICKETS: usize = 1;

/// What a thread backed by a ticket or suggestion represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    /// Private staff conversation.
    Ticket,
    /// Public idea with votes.
    Suggestion,
}

impl RequestKind {
    /// The tag stored on the thread, so both kinds are findable.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Ticket => "ticket",
            Self::Suggestion => "suggestion",
        }
    }
}

/// Validate a ticket or suggestion subject.
///
/// The subject becomes the thread title, so it follows the same limits as a
/// thread name and must not be blank.
pub fn validate_subject(subject: &str) -> Result<String, BotErr> {
    validate_name(subject).map_err(|_| {
        BotErr::user(
            t!(
                "error.request.subject",
                max = crate::handlers::thread::MAX_NAME_LEN
            )
            .to_string(),
            ErrorKind::InvalidValue,
        )
    })
}

/// Whether a member may open another ticket.
///
/// A member keeps a single open ticket so the staff queue does not fill with
/// duplicates from the same person.
pub fn can_open_ticket(open_tickets: usize) -> bool {
    open_tickets < MAX_OPEN_TICKETS
}

/// Render a suggestion thread body: the idea plus a vote prompt.
pub fn render_suggestion(author_id: &str, subject: &str, body: &str) -> String {
    t!(
        "suggestion.body",
        author = author_id,
        subject = subject,
        body = body
    )
    .to_string()
}

/// The vote tally of a suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VoteTally {
    pub up: i64,
    pub down: i64,
}

impl VoteTally {
    /// Net score shown on the suggestion.
    pub fn score(&self) -> i64 {
        self.up - self.down
    }

    /// Whether the community mostly agreed.
    pub fn approved(&self) -> bool {
        self.score() > 0
    }

    /// Tally the reactions of a suggestion message.
    ///
    /// Counts `VOTE_UP` and `VOTE_DOWN`; other reactions are ignored.
    pub fn from_reactions(reactions: &[(String, i64)]) -> Self {
        let mut tally = Self::default();
        for (emoji, count) in reactions {
            match emoji.as_str() {
                VOTE_UP => tally.up += count,
                VOTE_DOWN => tally.down += count,
                _ => {}
            }
        }
        tally
    }
}

/// Opens tickets and suggestions as threads.
pub struct RequestHandler {
    threads: Arc<dyn ThreadRepository>,
    guild_id: String,
}

impl RequestHandler {
    pub fn new(threads: Arc<dyn ThreadRepository>, guild_id: impl Into<String>) -> Self {
        Self {
            threads,
            guild_id: guild_id.into(),
        }
    }

    fn thread_handler(&self) -> ThreadHandler {
        ThreadHandler::new(self.threads.clone(), self.guild_id.clone())
    }

    /// Open a ticket thread for a member.
    ///
    /// `open_tickets` is how many the member already holds; the caller reads
    /// it from `list_by_owner` so the rule stays a pure predicate.
    pub async fn open_ticket(
        &self,
        channel_id: &str,
        owner_id: &str,
        subject: &str,
        thread: NewThread,
        open_tickets: usize,
    ) -> Result<ThreadRecord, BotErr> {
        let subject = validate_subject(subject)?;

        if !can_open_ticket(open_tickets) {
            return Err(BotErr::user(
                t!("reply.ticket.too_many").to_string(),
                ErrorKind::BlockedAction,
            ));
        }

        self.open(channel_id, owner_id, subject, thread, RequestKind::Ticket)
            .await
    }

    /// Open a suggestion thread for a member.
    pub async fn open_suggestion(
        &self,
        channel_id: &str,
        owner_id: &str,
        subject: &str,
        thread: NewThread,
    ) -> Result<ThreadRecord, BotErr> {
        let subject = validate_subject(subject)?;
        self.open(
            channel_id,
            owner_id,
            subject,
            thread,
            RequestKind::Suggestion,
        )
        .await
    }

    async fn open(
        &self,
        _channel_id: &str,
        owner_id: &str,
        subject: String,
        thread: NewThread,
        kind: RequestKind,
    ) -> Result<ThreadRecord, BotErr> {
        let mut tags = thread.tags.clone();
        tags.push(kind.tag().to_string());

        self.thread_handler()
            .create(NewThread {
                name: subject,
                owner_id: owner_id.to_string(),
                tags,
                ..thread
            })
            .await
    }

    /// Open tickets a member currently holds in a forum channel.
    pub async fn open_tickets(
        &self,
        channel_id: &str,
        owner_id: &str,
    ) -> Result<Vec<ThreadRecord>, BotErr> {
        let threads = self
            .threads
            .list_by_owner(&self.guild_id, channel_id, owner_id)
            .await?;

        Ok(threads
            .into_iter()
            .filter(|thread| {
                thread
                    .tags
                    .iter()
                    .any(|tag| tag == RequestKind::Ticket.tag())
            })
            .collect())
    }
}

#[cfg(test)]
mod tests;
