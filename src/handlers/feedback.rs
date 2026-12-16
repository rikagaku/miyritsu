//! User feedback (#55).
//!
//! Feedback is stored for review and, when a developer id is configured,
//! forwarded as a DM. Validation and rendering are pure functions so the
//! behavior is testable without Discord.

use std::sync::Arc;

use poise::serenity_prelude as serenity;
use serenity::all::{CreateMessage, UserId};

use crate::db::domain::{Feedback, NewFeedback};
use crate::db::repository::FeedbackRepository;
use crate::handlers::error::{BotErr, ErrorKind};

/// Minimum length of a useful feedback message.
pub const MIN_LEN: usize = 3;
/// Maximum length kept from a feedback message.
pub const MAX_LEN: usize = 1000;

/// Validate and normalize a feedback message.
///
/// Trims the input and rejects empty or too-short messages. Long messages
/// are clamped rather than rejected, matching the report reason handling.
pub fn sanitize(message: &str) -> Result<String, BotErr> {
    let trimmed = message.trim();

    if trimmed.chars().count() < MIN_LEN {
        return Err(BotErr::user(
            t!("error.feedback.too_short", min = MIN_LEN).to_string(),
            ErrorKind::InvalidValue,
        ));
    }

    Ok(if trimmed.chars().count() > MAX_LEN {
        trimmed.chars().take(MAX_LEN).collect()
    } else {
        trimmed.to_string()
    })
}

/// Render the DM sent to the developer for a stored feedback.
pub fn developer_message(feedback: &Feedback, guild_name: Option<&str>) -> String {
    let origin = match (&feedback.guild_id, guild_name) {
        (Some(_), Some(name)) => t!("log.feedback.origin.guild", name = name).to_string(),
        (Some(id), None) => t!("log.feedback.origin.guild_id", id = id).to_string(),
        (None, _) => t!("log.feedback.origin.dm").to_string(),
    };

    // The user's text is appended verbatim: it must never be treated as a
    // translation template (a `%` in it would otherwise be interpreted).
    format!(
        "{}\n\n{}",
        t!(
            "log.feedback.developer",
            author = feedback.author_id,
            origin = origin
        ),
        feedback.message
    )
}

/// Stores feedback and forwards it to the developer.
pub struct FeedbackHandler {
    repository: Arc<dyn FeedbackRepository>,
}

impl FeedbackHandler {
    pub fn new(repository: Arc<dyn FeedbackRepository>) -> Self {
        Self { repository }
    }

    /// Validate and persist a new feedback entry.
    pub async fn submit(
        &self,
        guild_id: Option<String>,
        author_id: String,
        message: &str,
        created_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<Feedback, BotErr> {
        let message = sanitize(message)?;

        self.repository
            .add(NewFeedback {
                guild_id,
                author_id,
                message,
                created_at,
            })
            .await
    }

    /// Forward a stored feedback to the developer, if configured.
    ///
    /// Delivery is best effort: the feedback is already persisted, so a
    /// closed DM must not fail the command.
    pub async fn forward(
        &self,
        http: &serenity::Http,
        developer_id: Option<UserId>,
        feedback: &Feedback,
        guild_name: Option<&str>,
    ) {
        let Some(developer_id) = developer_id else {
            return;
        };

        let content = developer_message(feedback, guild_name);
        if let Err(err) = developer_id
            .dm(http, CreateMessage::new().content(content))
            .await
        {
            tracing::warn!(%err, "failed to forward feedback to the developer");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;
    use crate::db::domain::NewFeedback;
    use async_trait::async_trait;
    use std::sync::Mutex;

    /// In-memory feedback repository for the handler tests.
    #[derive(Default)]
    struct FakeFeedback {
        stored: Mutex<Vec<Feedback>>,
    }

    #[async_trait]
    impl FeedbackRepository for FakeFeedback {
        async fn add(&self, feedback: NewFeedback) -> Result<Feedback, BotErr> {
            let stored = Feedback {
                id: "id-1".into(),
                guild_id: feedback.guild_id,
                author_id: feedback.author_id,
                message: feedback.message,
                created_at: feedback.created_at,
            };
            self.stored.lock().unwrap().push(stored.clone());
            Ok(stored)
        }

        async fn list(&self) -> Result<Vec<Feedback>, BotErr> {
            Ok(self.stored.lock().unwrap().clone())
        }
    }

    #[test]
    fn trims_and_keeps_valid_messages() {
        assert_eq!(sanitize("  great bot  ").unwrap(), "great bot");
    }

    #[test]
    fn rejects_empty_and_too_short_messages() {
        assert!(sanitize("").is_err());
        assert!(sanitize("   ").is_err());
        assert!(sanitize("hi").is_err());
        assert!(sanitize("ok!").is_ok());
    }

    #[test]
    fn clamps_long_messages() {
        let long = "x".repeat(MAX_LEN + 500);
        assert_eq!(sanitize(&long).unwrap().chars().count(), MAX_LEN);
    }

    #[test]
    fn developer_message_names_a_server() {
        let feedback = Feedback {
            id: "1".into(),
            guild_id: Some("42".into()),
            author_id: "7".into(),
            message: "nice".into(),
            created_at: chrono::Utc::now(),
        };
        let rendered = developer_message(&feedback, Some("Guild"));
        assert!(rendered.contains("<@7>"));
        assert!(rendered.contains("Guild"));
        assert!(rendered.contains("nice"));
    }

    #[test]
    fn developer_message_falls_back_to_the_id_and_dms() {
        let named = Feedback {
            id: "1".into(),
            guild_id: Some("42".into()),
            author_id: "7".into(),
            message: "nice".into(),
            created_at: chrono::Utc::now(),
        };
        assert!(developer_message(&named, None).contains("`42`"));

        let dm = Feedback {
            guild_id: None,
            ..named
        };
        assert!(developer_message(&dm, None).contains("direct message"));
    }

    #[tokio::test]
    async fn submit_validates_and_stores() {
        let repository = Arc::new(FakeFeedback::default());
        let handler = FeedbackHandler::new(repository.clone());

        let stored = handler
            .submit(
                Some("g".into()),
                "7".into(),
                "  great bot  ",
                chrono::Utc::now(),
            )
            .await
            .unwrap();

        assert_eq!(stored.message, "great bot");
        assert_eq!(repository.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn submit_rejects_short_messages_without_storing() {
        let repository = Arc::new(FakeFeedback::default());
        let handler = FeedbackHandler::new(repository.clone());

        assert!(handler
            .submit(None, "7".into(), "hi", chrono::Utc::now())
            .await
            .is_err());
        assert!(repository.list().await.unwrap().is_empty());
    }
}
