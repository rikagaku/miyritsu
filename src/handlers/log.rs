use poise::serenity_prelude as serenity;
use serenity::all::{CreateMessage, UserId};
use tracing::{error, info, warn};

use crate::handlers::error::BotErr;

/// Discord's hard limit for a single message's content.
const MESSAGE_LIMIT: usize = 2000;

/// Initialize the global tracing subscriber.
///
/// Level comes from `RUST_LOG` (defaults to `info`).
pub fn init() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Split a long body into `chunks` whose length never exceeds
/// Discord's per-message limit, preferring to break on newlines.
///
/// This is what fixes the old behaviour where a large error was
/// silently dropped (see issue #35).
pub fn split_message(content: &str, limit: usize) -> Vec<String> {
    if content.chars().count() <= limit {
        return vec![content.to_string()];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();

    for line in content.lines() {
        let mut line = line.to_string();
        // A single line larger than the limit has to be hard-split.
        while line.chars().count() > limit {
            let cut: String = line.chars().take(limit).collect();
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
            chunks.push(cut.clone());
            line = line.chars().skip(limit).collect();
        }

        let needed = line.chars().count() + 1; // +1 for the newline
        if current.chars().count() + needed > limit {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(&line);
    }

    if !current.is_empty() {
        chunks.push(current);
    }

    if chunks.is_empty() {
        chunks.push(String::new());
    }

    chunks
}

/// Send a (possibly long) error report to the developer's DM.
pub async fn report_to_developer(
    http: &serenity::Http,
    developer_id: UserId,
    error: &BotErr,
) -> Result<(), BotErr> {
    let body = format!(
        "**Internal error ({})**\n```\n{}\n```",
        error.kind, error.message
    );

    let chunks = split_message(&body, MESSAGE_LIMIT);
    let total = chunks.len();

    for (index, chunk) in chunks.into_iter().enumerate() {
        let content = if total > 1 {
            format!("({}/{})\n{}", index + 1, total, chunk)
        } else {
            chunk
        };

        if let Err(err) = developer_id
            .dm(http, CreateMessage::new().content(content))
            .await
        {
            warn!(%err, "failed to deliver error report to developer");
            return Err(err.into());
        }
    }

    Ok(())
}

/// Report an error: log it, and forward it to the developer if it is internal.
pub async fn report(http: Option<&serenity::Http>, developer_id: Option<UserId>, error: &BotErr) {
    if error.is_user_error() {
        info!(kind = %error.kind, message = %error.message, "user error");
        return;
    }

    error!(kind = %error.kind, message = %error.message, "internal error");

    if let (Some(http), Some(developer_id)) = (http, developer_id) {
        let _ = report_to_developer(http, developer_id, error).await;
    }
}

#[cfg(test)]
mod tests {
    use super::split_message;

    #[test]
    fn short_message_is_untouched() {
        assert_eq!(split_message("hello", 2000), vec!["hello"]);
    }

    #[test]
    fn long_message_is_split_under_limit() {
        let content = "a\n".repeat(1500);
        let chunks = split_message(&content, 2000);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.chars().count() <= 2000));
    }

    #[test]
    fn oversized_single_line_is_hard_split() {
        let content = "x".repeat(5000);
        let chunks = split_message(&content, 2000);
        assert!(chunks.iter().all(|c| c.chars().count() <= 2000));
        assert_eq!(chunks.concat(), content);
    }
}
