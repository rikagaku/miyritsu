use poise::serenity_prelude as serenity;
use serenity::all::User;

use crate::{
    db::domain::Punishment,
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::matchs,
    Context,
};

/// Render a single case as a Discord embed.
pub fn case_embed(punishment: &Punishment) -> serenity::CreateEmbed {
    let mut embed = serenity::CreateEmbed::new()
        .title(format!("Caso {}", punishment.case))
        .color(0x5865f2)
        .field("Tipo", punishment.kind.to_string(), true)
        .field("Usuário", format!("<@{}>", punishment.user_id), true)
        .field("Moderador", format!("<@{}>", punishment.moderator_id), true)
        .field("Motivo", punishment.reason.clone(), false)
        .field(
            "Criado em",
            punishment
                .created_at
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string(),
            true,
        )
        .field(
            "Revogado",
            if punishment.undone { "sim" } else { "não" },
            true,
        );

    if punishment.expires_at != punishment.created_at {
        embed = embed.field(
            "Expira em",
            punishment
                .expires_at
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string(),
            true,
        );
    }

    embed
}

/// Render a page of a user's cases.
pub fn list_embed(
    user: &User,
    cases: &[Punishment],
    page: usize,
    per_page: usize,
) -> serenity::CreateEmbed {
    let total = cases.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let page = page.clamp(1, total_pages);
    let start = (page - 1) * per_page;
    let slice = cases.iter().skip(start).take(per_page);

    let mut description = String::new();
    if total == 0 {
        description.push_str("**Nenhum caso foi encontrado!**");
    } else {
        for punishment in slice {
            description.push_str(&format!(
                "### Caso {} ({})\n**Tipo**: `{}`\n**Usuário**: <@{}>\n**Moderador**: <@{}>\n**Motivo**: {}\n\n",
                punishment.case,
                punishment.created_at.format("%Y-%m-%d %H:%M"),
                punishment.kind,
                punishment.user_id,
                punishment.moderator_id,
                punishment.reason,
            ));
        }
    }

    serenity::CreateEmbed::new()
        .title(format!("Casos de {}", user.name))
        .description(description)
        .footer(serenity::CreateEmbedFooter::new(format!(
            "Página {page}/{total_pages} — {total} caso(s)"
        )))
}

/// `/case <number>`
#[poise::command(slash_command, guild_only)]
pub async fn case(
    ctx: Context<'_>,
    #[description = "Case number"] case_number: i64,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());
    let punishment = handler.find(case_number).await?;

    match punishment {
        Some(punishment) => {
            ctx.send(poise::CreateReply::default().embed(case_embed(&punishment)))
                .await?;
        }
        None => {
            ctx.say(t!("reply.case.not_found", case = case_number))
                .await?;
        }
    }

    Ok(())
}

/// `/punishment list|undo|reason`
#[poise::command(slash_command, guild_only, subcommands("list", "undo", "reason"))]
pub async fn punishment(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// List a user's cases, one page at a time.
#[poise::command(slash_command, guild_only)]
pub async fn list(
    ctx: Context<'_>,
    #[description = "Whose cases to list"] user: User,
    #[description = "Page number"] page: Option<u64>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());
    let cases = handler.list_by_user(user.id).await?;

    ctx.send(poise::CreateReply::default().embed(list_embed(
        &user,
        &cases,
        page.unwrap_or(1) as usize,
        5,
    )))
    .await?;

    Ok(())
}

/// Undo a case and record the inverse punishment.
#[poise::command(slash_command, guild_only)]
pub async fn undo(
    ctx: Context<'_>,
    #[description = "Case number to undo"] case_number: i64,
    #[description = "Why are you undoing it?"] reason: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());
    let original = handler.find(case_number).await?.ok_or_else(|| {
        crate::handlers::error::BotError::user(
            t!("reply.case.not_found", case = case_number).to_string(),
            crate::handlers::error::ErrorKind::NotFound,
        )
    })?;

    let undo_type = original.kind.undo().ok_or_else(|| {
        crate::handlers::error::BotError::user(
            t!("reply.punishment.cannot_undo").to_string(),
            crate::handlers::error::ErrorKind::InvalidValue,
        )
    })?;

    handler.undo(case_number).await?;

    let now = ctx.created_at().to_utc();
    let undo_case = handler
        .add(
            serenity::UserId::new(original.user_id.parse().unwrap_or_default()),
            serenity::UserId::new(original.moderator_id.parse().unwrap_or_default()),
            undo_type,
            reason.clone(),
            now,
            now,
        )
        .await?;

    crate::handlers::event_log::edit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case_number,
        crate::handlers::event_log::LogEvent::CaseUndone {
            case: case_number,
            undo_case: undo_case.case,
            moderator: ctx.author().id.get().to_string(),
            reason,
        },
    )
    .await;

    ctx.say(t!("reply.punishment.undone")).await?;

    Ok(())
}

/// Change the reason of an existing case.
#[poise::command(slash_command, guild_only)]
pub async fn reason(
    ctx: Context<'_>,
    #[description = "Case number"] case_number: i64,
    #[description = "New reason"] new_reason: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;

    let handler = PunishmentHandler::new(guild_id, ctx.data().repositories.punishments.clone());
    handler.find(case_number).await?.ok_or_else(|| {
        crate::handlers::error::BotError::user(
            t!("reply.case.not_found", case = case_number).to_string(),
            crate::handlers::error::ErrorKind::NotFound,
        )
    })?;

    handler.edit_reason(case_number, &new_reason).await?;

    crate::handlers::event_log::edit_case(
        ctx.serenity_context().http.clone(),
        ctx.data(),
        guild_id,
        case_number,
        crate::handlers::event_log::LogEvent::CaseReasonEdited {
            case: case_number,
            moderator: ctx.author().id.get().to_string(),
            reason: new_reason,
        },
    )
    .await;

    ctx.say(t!("reply.punishment.reason_updated", case = case_number))
        .await?;

    Ok(())
}
