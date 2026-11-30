//! Move message content (attachments) from one channel to another.
//!
//! Flow: confirm in a dialog, then re-upload the attachments in small lots to
//! stay under Discord's per-message limits.

use poise::serenity_prelude as serenity;
use serenity::all::{
    ButtonStyle, ChannelId, CreateActionRow, CreateAttachment, CreateButton, CreateEmbed,
    CreateMessage, MessageId,
};

use crate::{
    handlers::error::{BotErr, ErrorKind},
    Context,
};

/// Discord sends at most 10 files per message.
pub const FILES_PER_LOT: usize = 4;
/// Pause between lots to be gentle with the API.
pub const LOT_DELAY_MS: u64 = 1_000;

/// Split items into lots of at most `per_lot`.
pub fn lots<T: Clone>(items: Vec<T>, per_lot: usize) -> Vec<Vec<T>> {
    if per_lot == 0 {
        return vec![items];
    }
    items.chunks(per_lot).map(|chunk| chunk.to_vec()).collect()
}

/// Collect every message id in a channel, walking backwards.
pub async fn fetch_all_message_ids(
    http: &serenity::Http,
    channel: ChannelId,
) -> Result<Vec<MessageId>, BotErr> {
    let mut ids = Vec::new();
    let mut before: Option<MessageId> = None;

    loop {
        let mut request = serenity::GetMessages::new().limit(100);
        if let Some(id) = before {
            request = request.before(id);
        }

        let batch = match channel.messages(http, request).await {
            Ok(batch) => batch,
            Err(err) => {
                return Err(BotErr::new(
                    format!("failed to fetch messages: {err}"),
                    ErrorKind::Other,
                    crate::handlers::error::ErrorOrigin::External,
                ));
            }
        };

        if batch.is_empty() {
            break;
        }

        before = batch.last().map(|message| message.id);
        ids.extend(batch.iter().map(|message| message.id));

        if batch.len() < 100 {
            break;
        }
    }

    Ok(ids)
}

/// Re-upload the attachments of `message` into `destination`.
pub async fn move_message(
    http: &serenity::Http,
    message_id: MessageId,
    origin: ChannelId,
    destination: ChannelId,
) -> Result<usize, BotErr> {
    let message = origin.message(http, message_id).await?;

    if message.attachments.is_empty() {
        return Ok(0);
    }

    let mut files = Vec::new();
    for attachment in &message.attachments {
        let bytes = attachment.download().await?;
        files.push(CreateAttachment::bytes(bytes, attachment.filename.clone()));
    }

    destination
        .send_message(http, CreateMessage::new().files(files))
        .await?;

    Ok(message.attachments.len())
}

/// Confirm dialog with cancel/confirm buttons.
async fn confirm(
    ctx: Context<'_>,
    origin: ChannelId,
    destination: ChannelId,
) -> Result<bool, BotErr> {
    let embed = CreateEmbed::new()
        .title("Mover conteúdo")
        .description(format!(
            "Mover as mensagens de <#{origin}> para <#{destination}>?\n\n\
             Os anexos serão baixados e reenviados em lotes."
        ))
        .field("Origem", format!("<#{origin}>"), true)
        .field("Destino", format!("<#{destination}>"), true);

    let buttons = CreateActionRow::Buttons(vec![
        CreateButton::new("cancel")
            .label("Cancelar")
            .style(ButtonStyle::Secondary),
        CreateButton::new("confirm")
            .label("Confirmar")
            .style(ButtonStyle::Danger),
    ]);

    let reply = ctx
        .send(
            poise::CreateReply::default()
                .embed(embed)
                .components(vec![buttons]),
        )
        .await?;

    let message = reply.into_message().await?;

    let interaction = message
        .await_component_interaction(ctx.serenity_context())
        .author_id(ctx.author().id)
        .timeout(std::time::Duration::from_secs(30))
        .await;

    match interaction {
        Some(press) => {
            let confirmed = press.data.custom_id == "confirm";
            press
                .create_response(
                    ctx.serenity_context(),
                    serenity::CreateInteractionResponse::Acknowledge,
                )
                .await
                .ok();
            Ok(confirmed)
        }
        None => Ok(false),
    }
}

/// Move the content of a channel into another one.
#[poise::command(slash_command, guild_only, required_permissions = "ADMINISTRATOR")]
pub async fn movecontent(
    ctx: Context<'_>,
    #[description = "Channel to move content from"] origin: serenity::GuildChannel,
    #[description = "Channel to move content to"] destination: serenity::GuildChannel,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    use crate::utils::matchs;
    matchs::ephemeral(&ctx, ephemeral).await?;

    if origin.id == destination.id {
        return Err(BotErr::user(
            "origin and destination must differ",
            ErrorKind::InvalidValue,
        ));
    }

    let origin_id = origin.id;
    let destination_id = destination.id;

    if !confirm(ctx, origin_id, destination_id).await? {
        ctx.say(t!("reply.movecontent.canceled")).await?;
        return Ok(());
    }

    let ids = fetch_all_message_ids(ctx.http(), origin_id).await?;
    let mut moved_files = 0usize;
    let mut failures = 0usize;
    let mut skipped = 0usize;

    for lot in lots(ids, FILES_PER_LOT) {
        for id in lot {
            match move_message(ctx.http(), id, origin_id, destination_id).await {
                Ok(0) => skipped += 1,
                Ok(count) => moved_files += count,
                Err(err) => {
                    failures += 1;
                    tracing::warn!(%err, message = %id, "failed to move a message");
                }
            }
        }

        tokio::time::sleep(std::time::Duration::from_millis(LOT_DELAY_MS)).await;
    }

    ctx.say(t!(
        "reply.movecontent.done",
        files = moved_files as i64,
        skipped = skipped as i64,
        failures = failures as i64
    ))
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_into_lots() {
        let items: Vec<u8> = (1..=9).collect();
        let result = lots(items, 4);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].len(), 4);
        assert_eq!(result[2], vec![9]);
    }

    #[test]
    fn empty_input_produces_no_lots() {
        assert!(lots::<u8>(vec![], 4).is_empty());
    }

    #[test]
    fn zero_per_lot_keeps_everything_together() {
        let result = lots(vec![1, 2, 3], 0);
        assert_eq!(result, vec![vec![1, 2, 3]]);
    }
}
