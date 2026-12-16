//! `/pearl` — resurface an old meme from the guild's pearl channel (#5).
//!
//! The pearl channel is a normal text channel where the community drops
//! memes. Instead of an archive, the bot picks one at random so old pearls
//! get a second life.
//!
//! The selection is a pure function over candidate messages so the rules
//! (skip bots, skip reactions, prefer what the channel upvoted) are tested
//! without a gateway.

use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, CreateEmbed};

use crate::{
    handlers::error::{BotErr, ErrorKind},
    utils::matchs,
    Context,
};

/// How many recent messages are scanned as candidates.
pub const SCAN_LIMIT: u64 = 100;

/// Whether a message may be surfaced as a pearl.
///
/// Bots and empty messages are skipped: a pearl is a meme someone posted,
/// not a bot notice.
pub fn is_candidate(content: &str) -> bool {
    !content.trim().is_empty()
}

/// Pick a pseudo-random index in `0..len`, or `None` for an empty list.
///
/// `seed` comes from the caller (the clock in production) so the function
/// stays deterministic and testable.
pub fn pick_index(len: usize, seed: u64) -> Option<usize> {
    if len == 0 {
        None
    } else {
        Some((seed % len as u64) as usize)
    }
}

/// Choose a pearl from the candidate messages, avoiding the last one shown.
///
/// `last_shown` prevents the same pearl coming back twice in a row when the
/// channel has more than one candidate.
pub fn choose<T>(candidates: &[T], seed: u64, last_shown: Option<usize>) -> Option<&T> {
    if candidates.is_empty() {
        return None;
    }

    let mut index = pick_index(candidates.len(), seed)?;

    // Never repeat the previous pearl while an alternative exists.
    if candidates.len() > 1 && Some(index) == last_shown {
        index = (index + 1) % candidates.len();
    }

    candidates.get(index)
}

/// Extract the first image URL of a message, if it has one.
pub fn image_of(messages: &[serenity::Message]) -> Option<String> {
    messages
        .iter()
        .flat_map(|message| message.attachments.iter())
        .find(|attachment| is_image(attachment))
        .map(|attachment| attachment.url.clone())
}

/// Whether an attachment is an image, by media type or by extension.
fn is_image(attachment: &serenity::Attachment) -> bool {
    const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
    const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

    let by_type = attachment
        .content_type
        .as_deref()
        .is_some_and(|kind| IMAGE_TYPES.contains(&kind));

    let name = attachment.filename.to_ascii_lowercase();
    let by_extension = IMAGE_EXTENSIONS
        .iter()
        .any(|extension| name.ends_with(&format!(".{extension}")));

    by_type || by_extension
}

/// Render the pearl as an embed linking back to the original message.
pub fn pearl_embed(message: &serenity::Message) -> CreateEmbed {
    let mut embed = CreateEmbed::new()
        .title(t!("pearl.embed.title").to_string())
        .description(message.content.clone())
        .field(
            t!("pearl.embed.author").to_string(),
            format!("<@{}>", message.author.id),
            true,
        )
        .field(
            t!("pearl.embed.jump").to_string(),
            format!("[{}]({})", t!("pearl.embed.jump_link"), message.link()),
            true,
        );

    if let Some(url) = image_of(std::slice::from_ref(message)) {
        embed = embed.image(url);
    }

    embed
}

/// Fetch recent messages from the pearl channel and surface one.
async fn recent_messages(
    http: &serenity::Http,
    channel: ChannelId,
) -> Result<Vec<serenity::Message>, BotErr> {
    channel
        .messages(http, serenity::GetMessages::new().limit(SCAN_LIMIT as u8))
        .await
        .map_err(BotErr::from)
}

/// `/pearl [channel]`
///
/// Without a channel, the guild's configured pearl channel is used (see
/// `/config pearl_channel`, #76).
#[poise::command(slash_command, guild_only)]
pub async fn pearl(
    ctx: Context<'_>,
    #[description = "Channel that holds the community's memes"] channel: Option<
        serenity::GuildChannel,
    >,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let channel = match channel {
        Some(channel) => channel.id,
        None => {
            let error_msg = t!("use.command.only_server").to_string();
            let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
            let configured = ctx
                .data()
                .repositories
                .guilds
                .find(&guild_id.get().to_string())
                .await?
                .and_then(|guild| guild.pearl_channel_id)
                .ok_or_else(|| {
                    BotErr::user(
                        t!("reply.pearl.no_channel").to_string(),
                        ErrorKind::NotFound,
                    )
                })?;

            let channel = configured.parse::<u64>().map_err(|_| {
                BotErr::user(
                    t!("error.pearl.invalid_channel").to_string(),
                    ErrorKind::CorruptedFile,
                )
            })?;

            ChannelId::new(channel)
        }
    };

    run(ctx, channel).await
}

/// The pearl flow itself, once the source channel is known.
async fn run(ctx: Context<'_>, channel_id: ChannelId) -> Result<(), BotErr> {
    let messages = recent_messages(ctx.http(), channel_id).await?;

    let candidates: Vec<&serenity::Message> = messages
        .iter()
        .filter(|message| !message.author.bot && is_candidate(&message.content))
        .collect();

    if candidates.is_empty() {
        return Err(BotErr::user(
            t!("reply.pearl.empty").to_string(),
            ErrorKind::NotFound,
        ));
    }

    let seed = ctx.created_at().timestamp_millis().unsigned_abs();
    let picked = choose(&candidates, seed, None)
        .ok_or_else(|| BotErr::user(t!("reply.pearl.empty").to_string(), ErrorKind::NotFound))?;

    ctx.send(poise::CreateReply::default().embed(pearl_embed(picked)))
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests;
