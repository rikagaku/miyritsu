//! `/help` — interactive, permission-aware guide to every command.

pub mod catalog;
pub mod view;
pub mod widgets;

#[cfg(test)]
mod tests;

use std::time::Duration;

use poise::serenity_prelude as serenity;

use crate::handlers::authorization;
use crate::handlers::error::BotErr;
use crate::handlers::permission::CommandAccess;
use crate::utils::matchs;
use crate::Context;

use self::view::{Action, Model, Session, View};

/// How long an interactive guide stays open without interaction.
const SESSION_TIMEOUT: Duration = Duration::from_secs(300);

async fn build_model_for(ctx: Context<'_>, locale: &str) -> Result<Model, BotErr> {
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let (roles, is_admin) = match ctx.author_member().await {
        Some(member) => (
            member
                .roles
                .iter()
                .map(|role| role.get().to_string())
                .collect::<Vec<_>>(),
            member
                .permissions
                .map(|permissions| permissions.administrator())
                .unwrap_or(false),
        ),
        None => (Vec::new(), false),
    };
    let is_developer = authorization::is_developer(ctx.data().developer_id, ctx.author().id);
    let guild = guild_id.get().to_string();
    let commands = &ctx.framework().options().commands;

    let permissions = ctx.data().permissions.clone();
    let permissions = permissions.read().unwrap_or_else(|e| e.into_inner());

    Ok(view::build_model(commands, locale, |root| {
        if is_developer {
            return CommandAccess {
                read: true,
                exec: true,
            };
        }
        permissions.resolve(&guild, root, &roles, is_admin)
    }))
}

/// Autocomplete for the optional command argument.
pub async fn autocomplete_target<'a>(
    ctx: Context<'a>,
    partial: &'a str,
) -> Vec<serenity::AutocompleteChoice> {
    let locale = view::locale_of(ctx.locale());
    let Ok(model) = build_model_for(ctx, locale).await else {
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

    let locale = view::locale_of(ctx.locale());
    let model = build_model_for(ctx, locale).await?;

    let mut session = Session::new(View::Home);
    if let Some(query) = target.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        match model.resolve_search(query) {
            Some(entry) => session.view = View::Command(entry.path.clone()),
            None => {
                session.notice =
                    Some(t!("help.ui.not_found", locale = locale, query = query).to_string());
            }
        }
    }

    let embed = widgets::render_embed(&model, &session, locale, false);
    let components = widgets::render_components(&model, &session, locale, false);
    let mut message = ctx
        .send(
            poise::CreateReply::default()
                .embed(embed)
                .components(components),
        )
        .await?
        .into_message()
        .await?;

    let author_id = ctx.author().id;

    loop {
        let Some(interaction) = message
            .await_component_interaction(ctx.serenity_context())
            .timeout(SESSION_TIMEOUT)
            .await
        else {
            let embed = widgets::render_embed(&model, &session, locale, true);
            let components = widgets::render_components(&model, &session, locale, true);
            let _ = message
                .edit(
                    ctx.serenity_context(),
                    serenity::EditMessage::new()
                        .embed(embed)
                        .components(components),
                )
                .await;
            break;
        };

        if interaction.user.id != author_id {
            widgets::refuse(&interaction, ctx, locale).await?;
            continue;
        }

        let action = view::parse_action(
            &interaction.data.custom_id,
            widgets::selected_value(&interaction),
        );

        if matches!(action, Some(Action::Close)) {
            let embed = widgets::render_embed(&model, &session, locale, true);
            let components = widgets::render_components(&model, &session, locale, true);
            widgets::update(&interaction, ctx, embed, components).await?;
            break;
        }

        if let Some(action) = action {
            session.apply(&model, action);
        }

        let embed = widgets::render_embed(&model, &session, locale, false);
        let components = widgets::render_components(&model, &session, locale, false);
        widgets::update(&interaction, ctx, embed, components).await?;
    }

    Ok(())
}
