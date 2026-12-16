//! `/clear`: delete recent messages from a given user (#25).
//!
//! Discord's bulk-delete endpoint refuses messages older than two weeks and
//! needs at least two messages, so the chosen messages are split into a bulk
//! batch and an individual-delete list. That split is a pure function so it can
//! be tested without a gateway.

use chrono::{DateTime, Duration, Utc};
use poise::serenity_prelude as serenity;
use serenity::all::{MessageId, UserId};

use crate::{handlers::error::BotErr, utils::matchs, Context};

/// Messages older than this cannot be bulk-deleted.
pub const BULK_AGE_DAYS: i64 = 14;
/// Bulk delete needs at least two messages.
pub const BULK_MIN: usize = 2;
/// Discord caps a bulk delete at 100 messages.
pub const BULK_MAX: usize = 100;

/// A message considered for deletion, detached from serenity's `Message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: MessageId,
    pub author_id: UserId,
    pub created_at: DateTime<Utc>,
    /// Pinned messages are never deleted (#91): Discord's bulk delete
    /// would also remove them.
    pub pinned: bool,
}

/// How the selected messages will be deleted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeletionPlan {
    /// Messages eligible for a single bulk-delete call (<= 100).
    pub bulk: Vec<MessageId>,
    /// Messages that must be deleted one by one (too old or alone).
    pub individual: Vec<MessageId>,
}

/// Keep the messages authored by `author`, excluding pinned ones (#91).
pub fn filter_by_author(messages: &[Candidate], author: UserId) -> Vec<Candidate> {
    messages
        .iter()
        .filter(|message| message.author_id == author && !message.pinned)
        .cloned()
        .collect()
}

/// Split messages into bulk-deletable and individually-deletable lists.
///
/// A message is bulk-eligible when it is newer than two weeks. If fewer than
/// two are eligible, all are moved to individual deletes: the bulk endpoint
/// rejects a single message.
pub fn partition(messages: &[Candidate], now: DateTime<Utc>) -> DeletionPlan {
    let cutoff = now - Duration::days(BULK_AGE_DAYS);
    let mut bulk = Vec::new();
    let mut individual = Vec::new();

    for message in messages {
        if message.created_at > cutoff {
            bulk.push(message.id);
        } else {
            individual.push(message.id);
        }
    }

    if bulk.len() < BULK_MIN {
        individual.append(&mut bulk);
    }

    DeletionPlan { bulk, individual }
}

/// Fetch up to `amount` recent messages in a channel.
async fn recent_messages(
    http: &serenity::Http,
    channel: serenity::all::ChannelId,
    amount: u64,
) -> Result<Vec<Candidate>, BotErr> {
    let limit = amount.clamp(1, 100) as u8;
    let messages = channel
        .messages(http, serenity::GetMessages::new().limit(limit))
        .await?;

    Ok(messages
        .into_iter()
        .map(|message| Candidate {
            id: message.id,
            author_id: message.author.id,
            created_at: message.timestamp.to_utc(),
            pinned: message.pinned,
        })
        .collect())
}

/// Delete the planned messages, returning how many were removed.
pub async fn execute(
    http: &serenity::Http,
    channel: serenity::all::ChannelId,
    plan: &DeletionPlan,
) -> Result<usize, BotErr> {
    let mut deleted = 0usize;

    for batch in plan.bulk.chunks(BULK_MAX) {
        channel.delete_messages(http, batch.to_vec()).await?;
        deleted += batch.len();
    }

    for id in &plan.individual {
        channel.delete_message(http, *id).await?;
        deleted += 1;
    }

    Ok(deleted)
}

/// Delete recent messages from a user in this channel.
#[poise::command(slash_command, guild_only)]
pub async fn clear(
    ctx: Context<'_>,
    #[description = "Whose messages to delete"] user: serenity::User,
    #[description = "How many messages to scan (1-100)"] amount: u64,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let channel = ctx.channel_id();
    let messages = recent_messages(ctx.http(), channel, amount).await?;

    let selected = filter_by_author(&messages, user.id);
    let plan = partition(&selected, ctx.created_at().to_utc());
    let deleted = execute(ctx.http(), channel, &plan).await?;

    ctx.say(t!(
        "reply.clear.done",
        user = user.name.clone(),
        deleted = deleted as i64
    ))
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: u64, author: u64, age_days: i64) -> Candidate {
        let now = Utc::now();
        Candidate {
            id: MessageId::new(id),
            author_id: UserId::new(author),
            created_at: now - Duration::days(age_days),
            pinned: false,
        }
    }

    #[test]
    fn pinned_messages_are_never_deleted() {
        // #91: Discord's bulk delete would also remove pinned messages.
        let mut pinned = candidate(1, 111, 0);
        pinned.pinned = true;
        let messages = vec![pinned, candidate(2, 111, 0)];
        let filtered = filter_by_author(&messages, UserId::new(111));
        assert_eq!(
            filtered.iter().map(|m| m.id.get()).collect::<Vec<_>>(),
            vec![2]
        );
    }

    #[test]
    fn keeps_only_the_target_author_messages() {
        let messages = vec![
            candidate(1, 111, 0),
            candidate(2, 222, 0),
            candidate(3, 111, 0),
        ];
        let filtered = filter_by_author(&messages, UserId::new(111));
        assert_eq!(
            filtered.iter().map(|m| m.id.get()).collect::<Vec<_>>(),
            vec![1, 3]
        );
    }

    #[test]
    fn recent_messages_go_to_bulk() {
        let now = Utc::now();
        let messages = vec![
            Candidate {
                id: MessageId::new(1),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            },
            Candidate {
                id: MessageId::new(2),
                author_id: UserId::new(1),
                created_at: now - Duration::days(1),
                pinned: false,
            },
        ];
        let plan = partition(&messages, now);
        assert_eq!(plan.bulk.len(), 2);
        assert!(plan.individual.is_empty());
    }

    #[test]
    fn old_messages_go_to_individual_deletes() {
        let now = Utc::now();
        let messages = vec![
            Candidate {
                id: MessageId::new(1),
                author_id: UserId::new(1),
                created_at: now - Duration::days(BULK_AGE_DAYS + 1),
                pinned: false,
            },
            Candidate {
                id: MessageId::new(2),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            },
            Candidate {
                id: MessageId::new(3),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            },
        ];
        let plan = partition(&messages, now);
        assert_eq!(plan.individual, vec![MessageId::new(1)]);
        assert_eq!(plan.bulk, vec![MessageId::new(2), MessageId::new(3)]);
    }

    #[test]
    fn a_single_recent_message_is_deleted_individually() {
        // The bulk endpoint rejects a single message.
        let now = Utc::now();
        let messages = vec![Candidate {
            id: MessageId::new(9),
            author_id: UserId::new(1),
            created_at: now,
            pinned: false,
        }];
        let plan = partition(&messages, now);
        assert!(plan.bulk.is_empty());
        assert_eq!(plan.individual, vec![MessageId::new(9)]);
    }

    #[test]
    fn boundary_of_exactly_two_weeks_goes_individual() {
        // `> cutoff` is the rule, so a message exactly at the cutoff is old.
        let now = Utc::now();
        let messages = vec![
            Candidate {
                id: MessageId::new(1),
                author_id: UserId::new(1),
                created_at: now - Duration::days(BULK_AGE_DAYS),
                pinned: false,
            },
            Candidate {
                id: MessageId::new(2),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            },
            Candidate {
                id: MessageId::new(3),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            },
        ];
        let plan = partition(&messages, now);
        assert_eq!(plan.individual, vec![MessageId::new(1)]);
        assert_eq!(plan.bulk, vec![MessageId::new(2), MessageId::new(3)]);
    }

    #[test]
    fn empty_selection_produces_an_empty_plan() {
        let plan = partition(&[], Utc::now());
        assert!(plan.bulk.is_empty() && plan.individual.is_empty());
    }

    #[test]
    fn bulk_chunks_never_exceed_the_api_cap() {
        let now = Utc::now();
        let messages: Vec<Candidate> = (0..150)
            .map(|i| Candidate {
                id: MessageId::new(i as u64 + 1),
                author_id: UserId::new(1),
                created_at: now,
                pinned: false,
            })
            .collect();

        let plan = partition(&messages, now);
        assert_eq!(plan.bulk.len(), 150);
        // The executor splits into chunks of BULK_MAX.
        assert_eq!(plan.bulk.chunks(BULK_MAX).count(), 2);
    }
}
