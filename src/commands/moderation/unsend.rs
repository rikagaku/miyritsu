//! `/unsend` — remove a message sent by the bot by its id (#82).
//!
//! For cleaning up the bot's own artifacts: report embeds, reason prompts
//! in DMs, etc. Only the bot's messages can be removed.

use poise::serenity_prelude as serenity;
use serenity::all::MessageId;

use crate::{
    handlers::error::{BotErr, ErrorKind},
    utils::matchs,
    Context,
};

/// Parse the raw id argument into a `MessageId`.
pub fn parse_message_id(raw: &str) -> Result<MessageId, BotErr> {
    raw.trim().parse::<u64>().map(MessageId::new).map_err(|_| {
        BotErr::user(
            t!("reply.unsend.invalid_id").to_string(),
            ErrorKind::InvalidValue,
        )
    })
}

/// Only the bot's own messages may be removed.
pub fn ensure_bot_message(message: &serenity::Message) -> Result<(), BotErr> {
    if message.author.bot {
        Ok(())
    } else {
        Err(BotErr::user(
            t!("reply.unsend.not_a_bot_message").to_string(),
            ErrorKind::InvalidValue,
        ))
    }
}

/// Remove a message sent by the bot, by its id (#82).
#[poise::command(slash_command)]
pub async fn unsend(
    ctx: Context<'_>,
    #[description = "Id of the bot's message"] message_id: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let id = parse_message_id(&message_id)?;

    // The message must exist in this channel and belong to the bot; a
    // failed fetch means unknown message here.
    let message = ctx
        .channel_id()
        .message(ctx.http(), id)
        .await
        .map_err(|_| {
            BotErr::user(
                t!("reply.unsend.not_found").to_string(),
                ErrorKind::NotFound,
            )
        })?;
    ensure_bot_message(&message)?;

    ctx.channel_id()
        .delete_message(ctx.http(), id)
        .await
        .map_err(|_| {
            BotErr::user(
                t!("reply.unsend.not_found").to_string(),
                ErrorKind::NotFound,
            )
        })?;

    ctx.say(t!("reply.unsend.done").to_string()).await?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    #[test]
    fn parses_numeric_ids() {
        assert_eq!(parse_message_id("12345").unwrap(), MessageId::new(12345));
        // Surrounding whitespace is tolerated.
        assert_eq!(parse_message_id(" 12345 ").unwrap(), MessageId::new(12345));
    }

    #[test]
    fn rejects_non_numeric_ids() {
        assert!(parse_message_id("").is_err());
        assert!(parse_message_id("abc").is_err());
        // Message links are not ids; the id alone is the contract (#82).
        assert!(parse_message_id("https://discord.com/channels/1/2/3").is_err());
    }

    #[test]
    fn only_the_bots_own_messages_pass_the_guard() {
        // A default message's author is not a bot: refused.
        let human = serenity::Message::default();
        assert!(ensure_bot_message(&human).is_err());

        // A bot message passes.
        let mut bots = serenity::Message::default();
        bots.author = serde_json::from_value(serde_json::json!({
            "id": "1",
            "username": "bot",
            "discriminator": "0",
            "bot": true,
        }))
        .unwrap();
        assert!(ensure_bot_message(&bots).is_ok());
    }
}
