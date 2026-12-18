//! Session construction and the message-scoped interaction loop for `/help`.

use std::time::Duration;

use poise::serenity_prelude as serenity;

use super::view::{Action, Model, Session, View};
use super::widgets;
use crate::handlers::authorization;
use crate::handlers::error::BotErr;
use crate::handlers::permission::CommandAccess;
use crate::utils::matchs;
use crate::Context;

/// How long an interactive guide stays open without interaction.
const SESSION_TIMEOUT: Duration = Duration::from_secs(300);

/// Whether the session loop should keep listening or close the message.
enum Flow {
    Continue,
    Stop,
}

/// Resolve every root command for the invoking member and build the model.
pub async fn build_model_for(ctx: Context<'_>, locale: &str) -> Result<Model, BotErr> {
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
    let (roles, is_admin) = member_roles(ctx).await;
    let is_developer = authorization::is_developer(ctx.data().developer_id, ctx.author().id);
    let guild = guild_id.get().to_string();
    let commands = &ctx.framework().options().commands;

    let permissions = ctx.data().permissions.clone();
    let permissions = permissions.read().unwrap_or_else(|e| e.into_inner());

    Ok(super::view::build_model(commands, locale, |root| {
        if is_developer {
            return CommandAccess {
                read: true,
                exec: true,
            };
        }
        permissions.resolve(&guild, root, &roles, is_admin)
    }))
}

async fn member_roles(ctx: Context<'_>) -> (Vec<String>, bool) {
    match ctx.author_member().await {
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
    }
}

/// Build the starting session, applying a direct lookup when given.
pub fn initial_session(model: &Model, target: Option<&str>, locale: &str) -> Session {
    let mut session = Session::new(View::Home);
    let Some(query) = target.map(str::trim).filter(|query| !query.is_empty()) else {
        return session;
    };

    match model.resolve_search(query) {
        Some(entry) => session.view = View::Command(entry.path.clone()),
        None => {
            session.notice =
                Some(t!("help.ui.not_found", locale = locale, query = query).to_string());
        }
    }
    session
}

async fn expire_message(
    ctx: Context<'_>,
    message: &mut serenity::Message,
    model: &Model,
    session: &Session,
    locale: &str,
) {
    let (embed, components) = widgets::page(model, session, locale, true);
    let _ = message
        .edit(
            ctx.serenity_context(),
            serenity::EditMessage::new()
                .embed(embed)
                .components(components),
        )
        .await;
}

async fn handle_interaction(
    ctx: Context<'_>,
    model: &Model,
    session: &mut Session,
    locale: &str,
    author_id: serenity::UserId,
    interaction: &serenity::ComponentInteraction,
) -> Result<Flow, BotErr> {
    if interaction.user.id != author_id {
        widgets::refuse(interaction, ctx, locale).await?;
        return Ok(Flow::Continue);
    }

    let action = super::view::parse_action(
        &interaction.data.custom_id,
        widgets::selected_value(interaction),
    );
    if matches!(action, Some(Action::Close)) {
        let (embed, components) = widgets::page(model, session, locale, true);
        widgets::update(interaction, ctx, embed, components).await?;
        return Ok(Flow::Stop);
    }
    if let Some(action) = action {
        session.apply(model, action);
    }

    let (embed, components) = widgets::page(model, session, locale, false);
    widgets::update(interaction, ctx, embed, components).await?;
    Ok(Flow::Continue)
}

/// Listen on one guide message until Close or timeout.
pub async fn run_session(
    ctx: Context<'_>,
    model: &Model,
    locale: &str,
    author_id: serenity::UserId,
    mut session: Session,
    mut message: serenity::Message,
) -> Result<(), BotErr> {
    loop {
        let Some(interaction) = message
            .await_component_interaction(ctx.serenity_context())
            .timeout(SESSION_TIMEOUT)
            .await
        else {
            expire_message(ctx, &mut message, model, &session, locale).await;
            break;
        };

        match handle_interaction(ctx, model, &mut session, locale, author_id, &interaction).await? {
            Flow::Continue => {}
            Flow::Stop => break,
        }
    }
    Ok(())
}
