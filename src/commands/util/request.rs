use poise::serenity_prelude as serenity;

use crate::{
    db::domain::NewThread,
    handlers::{error::BotErr, request::RequestHandler},
    utils::matchs,
    Context,
};

async fn handler(ctx: Context<'_>) -> Result<RequestHandler, BotErr> {
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
    Ok(RequestHandler::new(
        ctx.data().repositories.threads.clone(),
        guild_id.get().to_string(),
    ))
}

fn new_thread(ctx: Context<'_>, forum: &serenity::GuildChannel, subject: &str) -> NewThread {
    NewThread {
        guild_id: ctx
            .guild_id()
            .map(|g| g.get().to_string())
            .unwrap_or_default(),
        channel_id: forum.id.get().to_string(),
        // The real thread id comes from Discord once the thread exists.
        thread_id: format!("{}-{}", forum.id.get(), ctx.author().id.get()),
        name: subject.to_string(),
        starter_message_id: None,
        owner_id: ctx.author().id.get().to_string(),
        tags: Vec::new(),
        created_at: ctx.created_at().to_utc(),
    }
}

/// Open a private staff ticket.
#[poise::command(slash_command, guild_only)]
pub async fn ticket(
    ctx: Context<'_>,
    #[description = "Forum channel that hosts tickets"] forum: serenity::GuildChannel,
    #[description = "Short subject"] subject: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let open = handler
        .open_tickets(
            &forum.id.get().to_string(),
            &ctx.author().id.get().to_string(),
        )
        .await?;

    let thread = new_thread(ctx, &forum, &subject);
    let opened = handler
        .open_ticket(
            &forum.id.get().to_string(),
            &ctx.author().id.get().to_string(),
            &subject,
            thread,
            open.len(),
        )
        .await?;

    ctx.say(t!("reply.ticket.opened", subject = opened.name))
        .await?;
    Ok(())
}

/// Suggest an idea. The staff reviews the vote tally.
#[poise::command(slash_command, guild_only, subcommands("tally"))]
pub async fn suggest(
    ctx: Context<'_>,
    #[description = "Forum channel that hosts suggestions"] forum: serenity::GuildChannel,
    #[description = "Short subject"] subject: String,
    #[description = "Why should we do it?"] body: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let thread = new_thread(ctx, &forum, &subject);
    let opened = handler
        .open_suggestion(
            &forum.id.get().to_string(),
            &ctx.author().id.get().to_string(),
            &subject,
            thread,
        )
        .await?;

    let rendered = crate::handlers::request::render_suggestion(
        &ctx.author().id.get().to_string(),
        &opened.name,
        &body,
    );

    // React with the vote pair so the community can tally straight away.
    let sent = ctx.say(rendered).await?;
    let message = sent.into_message().await?;
    if let Err(err) = message
        .react(
            ctx.http(),
            serenity::all::ReactionType::Unicode(crate::handlers::request::VOTE_UP.to_string()),
        )
        .await
    {
        tracing::warn!(%err, "failed to add the upvote reaction");
    }
    if let Err(err) = message
        .react(
            ctx.http(),
            serenity::all::ReactionType::Unicode(crate::handlers::request::VOTE_DOWN.to_string()),
        )
        .await
    {
        tracing::warn!(%err, "failed to add the downvote reaction");
    }

    Ok(())
}

/// Show the vote tally of a suggestion message.
#[poise::command(slash_command, guild_only)]
pub async fn tally(
    ctx: Context<'_>,
    #[description = "Message id (or link) of the suggestion"] message_id: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let id = message_id
        .trim()
        .rsplit('/')
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .map(serenity::all::MessageId::new)
        .ok_or_else(|| {
            BotErr::user(
                t!("reply.suggest.invalid_message").to_string(),
                crate::handlers::error::ErrorKind::InvalidValue,
            )
        })?;

    let message = ctx.channel_id().message(ctx.http(), id).await?;

    let counts: Vec<(String, i64)> = message
        .reactions
        .iter()
        .map(|reaction| (reaction.reaction_type.to_string(), reaction.count as i64))
        .collect();

    let tally = crate::handlers::request::VoteTally::from_reactions(&counts);

    ctx.say(t!(
        "reply.suggest.tally",
        up = tally.up,
        down = tally.down,
        score = tally.score(),
        approved = if tally.approved() {
            t!("reply.suggest.approved").to_string()
        } else {
            t!("reply.suggest.rejected").to_string()
        }
    ))
    .await?;

    Ok(())
}
