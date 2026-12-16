use poise::serenity_prelude as serenity;
use serenity::all::User;

use crate::{
    db::domain::{NewPunishment, Punishment, PunishmentType},
    handlers::{error::BotErr, punishment::PunishmentHandler},
    utils::matchs,
    Context,
};

/// Render a single case as a Discord embed.
pub fn case_embed(punishment: &Punishment) -> serenity::CreateEmbed {
    let mut embed = serenity::CreateEmbed::new()
        .title(t!("case.embed.title", case = punishment.case).to_string())
        .color(0x5865f2)
        .field(
            t!("log.field.kind").to_string(),
            punishment.kind.to_string(),
            true,
        )
        .field(
            t!("log.field.user").to_string(),
            format!("<@{}>", punishment.user_id),
            true,
        )
        .field(
            t!("log.field.moderator").to_string(),
            format!("<@{}>", punishment.moderator_id),
            true,
        )
        .field(
            t!("log.field.reason").to_string(),
            punishment.reason.clone(),
            false,
        )
        .field(
            t!("case.embed.created_at").to_string(),
            punishment
                .created_at
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string(),
            true,
        )
        .field(
            t!("case.embed.undone").to_string(),
            t!(if punishment.undone {
                "case.embed.yes"
            } else {
                "case.embed.no"
            })
            .to_string(),
            true,
        );

    if punishment.expires_at != punishment.created_at {
        embed = embed.field(
            t!("case.embed.expires_at").to_string(),
            punishment
                .expires_at
                .format("%Y-%m-%d %H:%M:%S UTC")
                .to_string(),
            true,
        );
    }

    embed
}

/// Build the inverse case of `original`.
///
/// The revocation is credited to `performer` — the staff member who ran the
/// command — never to the moderator of the original case (#86). The log
/// embed uses the same attribution, so the two artifacts agree.
pub fn undo_case(
    original: &Punishment,
    kind: PunishmentType,
    performer: serenity::UserId,
    reason: String,
    now: chrono::DateTime<chrono::Utc>,
) -> NewPunishment {
    NewPunishment {
        guild_id: original.guild_id.clone(),
        user_id: original.user_id.clone(),
        moderator_id: performer.get().to_string(),
        kind,
        reason,
        created_at: now,
        expires_at: now,
    }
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
        description.push_str(&t!("case.list.empty"));
    } else {
        for punishment in slice {
            description.push_str(&t!(
                "case.list.entry",
                case = punishment.case,
                date = punishment.created_at.format("%Y-%m-%d %H:%M"),
                kind = punishment.kind,
                user = punishment.user_id,
                moderator = punishment.moderator_id,
                reason = punishment.reason
            ));
        }
    }

    serenity::CreateEmbed::new()
        .title(t!("case.list.title", user = user.name).to_string())
        .description(description)
        .footer(serenity::CreateEmbedFooter::new(
            t!(
                "case.list.footer",
                page = page,
                total_pages = total_pages,
                total = total
            )
            .to_string(),
        ))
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
        .add_record(undo_case(
            &original,
            undo_type,
            ctx.author().id,
            reason.clone(),
            now,
        ))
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

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;
    use crate::db::domain::PunishmentType;
    use chrono::{TimeZone, Utc};

    fn case_record(undone: bool) -> Punishment {
        let created = Utc.timestamp_millis_opt(0).single().unwrap();
        Punishment {
            case: 7,
            guild_id: "g".into(),
            user_id: "111".into(),
            moderator_id: "222".into(),
            kind: PunishmentType::Warn,
            reason: "spam".into(),
            created_at: created,
            expires_at: created,
            undone,
        }
    }

    fn json_of(embed: &serenity::CreateEmbed) -> serde_json::Value {
        serde_json::to_value(embed).unwrap()
    }

    #[test]
    fn case_embed_carries_the_case_details() {
        let json = json_of(&case_embed(&case_record(false)));
        assert_eq!(json["title"], "Case 7");
        assert_eq!(json["color"], 0x5865f2);
        let fields = json["fields"].as_array().unwrap();
        assert!(fields
            .iter()
            .any(|f| f["name"] == "Reason" && f["value"] == "spam"));
        assert!(fields
            .iter()
            .any(|f| f["name"] == "Revoked" && f["value"] == "no"));
    }

    #[test]
    fn case_embed_marks_a_revoked_case() {
        let json = json_of(&case_embed(&case_record(true)));
        let fields = json["fields"].as_array().unwrap();
        assert!(fields
            .iter()
            .any(|f| f["name"] == "Revoked" && f["value"] == "yes"));
    }

    #[test]
    fn case_embed_shows_expiry_only_when_it_differs() {
        let mut expired = case_record(false);
        expired.expires_at = expired.created_at + chrono::Duration::hours(1);
        let json = json_of(&case_embed(&expired));
        let fields = json["fields"].as_array().unwrap();
        assert!(fields.iter().any(|f| f["name"] == "Expires at"));
    }

    #[test]
    fn list_embed_reports_when_there_are_no_cases() {
        let user = serenity::all::User::default();
        let json = json_of(&list_embed(&user, &[], 1, 5));
        assert_eq!(json["description"], "**No case was found!**");
    }

    #[test]
    fn list_embed_renders_the_cases_of_the_page() {
        let user = serenity::all::User::default();
        let cases = vec![case_record(false), case_record(true)];
        let json = json_of(&list_embed(&user, &cases, 1, 5));
        let description = json["description"].as_str().unwrap();
        assert!(description.contains("spam"));
        assert!(description.contains("Case 7"));
    }

    #[test]
    fn the_undo_case_is_credited_to_who_performed_it() {
        // #86: the revocation must name the staff member running the
        // command, never the moderator of the original case.
        let performer = serenity::all::UserId::new(999);
        let now = Utc::now();
        let record = undo_case(
            &case_record(false),
            PunishmentType::Unwarn,
            performer,
            "mistake".into(),
            now,
        );

        assert_eq!(record.moderator_id, "999");
        assert_eq!(record.user_id, "111"); // the punished user stays the target
        assert_eq!(record.kind, PunishmentType::Unwarn);
        assert_eq!(record.reason, "mistake");
        assert_eq!(record.created_at, now);
    }
}
