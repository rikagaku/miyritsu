//! `/help` — interactive, permission-aware guide to every command.

pub mod catalog;
mod session;
pub mod view;
pub mod widgets;

#[cfg(test)]
mod tests;

use poise::serenity_prelude as serenity;

use crate::handlers::error::BotErr;
use crate::utils::matchs;
use crate::Context;

use self::view::locale_of;

/// Autocomplete for the optional command argument.
pub async fn autocomplete_target<'a>(
    ctx: Context<'a>,
    partial: &'a str,
) -> Vec<serenity::AutocompleteChoice> {
    let locale = locale_of(ctx.locale());
    let Ok(model) = session::build_model_for(ctx, locale).await else {
        return Vec::new();
    };
    model
        .suggestions(partial)
        .into_iter()
        .map(|suggestion| serenity::AutocompleteChoice::new(suggestion.label, suggestion.value))
        .collect()
}

/// Browse every command you can see on this server.
#[poise::command(slash_command, guild_only)]
pub async fn help(
    ctx: Context<'_>,
    #[description = "Command or subcommand to open directly"]
    #[autocomplete = "autocomplete_target"]
    target: Option<String>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let locale = locale_of(ctx.locale());
    let model = session::build_model_for(ctx, locale).await?;
    let session = session::initial_session(&model, target.as_deref(), locale);

    let (embed, components) = widgets::page(&model, &session, locale, false);
    let message = ctx
        .send(
            poise::CreateReply::default()
                .embed(embed)
                .components(components),
        )
        .await?
        .into_message()
        .await?;

    session::run_session(ctx, &model, locale, ctx.author().id, session, message).await
}
