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

/// Refuse a channel that is not a forum channel (#88).
async fn require_forum(forum: &serenity::GuildChannel) -> Result<(), BotErr> {
    if forum.kind == serenity::ChannelType::Forum {
        return Ok(());
    }

    Err(BotErr::user(
        t!("error.channel.not_forum").to_string(),
        crate::handlers::error::ErrorKind::InvalidValue,
    ))
}

/// Create the thread on Discord and return it with its starter message.
///
/// The thread is created as a forum post (#88); the starter body makes the
/// post readable on its own.
async fn create_thread(
    ctx: Context<'_>,
    forum: &serenity::GuildChannel,
    subject: &str,
    starter_body: String,
) -> Result<(serenity::GuildChannel, String), BotErr> {
    let created = forum
        .id
        .create_forum_post(
            ctx.serenity_context(),
            serenity::CreateForumPost::new(
                subject.to_string(),
                serenity::CreateMessage::new().content(starter_body),
            ),
        )
        .await?;

    let starter = created
        .last_message_id
        .map(|id| id.get().to_string())
        .ok_or_else(|| {
            BotErr::internal(
                "forum post was created without a starter message",
                crate::handlers::error::ErrorKind::NotFound,
            )
        })?;

    Ok((created, starter))
}

fn indexed_thread(
    ctx: Context<'_>,
    forum: &serenity::GuildChannel,
    thread: &serenity::GuildChannel,
    starter: String,
    name: &str,
) -> NewThread {
    NewThread {
        guild_id: ctx
            .guild_id()
            .map(|g| g.get().to_string())
            .unwrap_or_default(),
        channel_id: forum.id.get().to_string(),
        thread_id: thread.id.get().to_string(),
        name: name.to_string(),
        starter_message_id: Some(starter),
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

    require_forum(&forum).await?;

    let open = handler
        .open_tickets(
            &forum.id.get().to_string(),
            &ctx.author().id.get().to_string(),
        )
        .await?;

    let subject = crate::handlers::thread::validate_name(&subject)?;

    // Discord side first (#88): a real forum post the staff can read.
    let (thread, starter) = create_thread(
        ctx,
        &forum,
        &subject,
        t!(
            "ticket.starter",
            author = ctx.author().id.get(),
            subject = subject
        )
        .to_string(),
    )
    .await?;

    let opened = handler
        .open_ticket(
            &ctx.author().id.get().to_string(),
            &subject,
            indexed_thread(ctx, &forum, &thread, starter, &subject),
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

    require_forum(&forum).await?;

    let subject = crate::handlers::thread::validate_name(&subject)?;

    // Discord side first (#88): the suggestion lives in the forum post, so
    // the tally reads the thread's starter message.
    let (thread, starter) = create_thread(
        ctx,
        &forum,
        &subject,
        crate::handlers::request::render_suggestion(
            &ctx.author().id.get().to_string(),
            &subject,
            &body,
        ),
    )
    .await?;

    let opened = handler
        .open_suggestion(
            &ctx.author().id.get().to_string(),
            &subject,
            indexed_thread(ctx, &forum, &thread, starter, &subject),
        )
        .await?;

    seed_votes(ctx, &thread).await;

    ctx.say(t!(
        "reply.suggest.opened",
        subject = opened.name,
        thread = thread.id.get()
    ))
    .await?;
    Ok(())
}

/// Seed the 👍/👎 pair on the suggestion's starter message.
///
/// Failure to seed is logged: the votes can still be cast by hand.
async fn seed_votes(ctx: Context<'_>, thread: &serenity::GuildChannel) {
    let Some(starter_id) = thread.last_message_id else {
        return;
    };

    for emoji in [
        serenity::all::ReactionType::Unicode(crate::handlers::request::VOTE_UP.to_string()),
        serenity::all::ReactionType::Unicode(crate::handlers::request::VOTE_DOWN.to_string()),
    ] {
        if let Err(err) = thread
            .id
            .create_reaction(ctx.http(), starter_id, emoji)
            .await
        {
            tracing::warn!(%err, "failed to seed a suggestion vote reaction");
        }
    }
}

/// The numeric tail of a message id or link, when it parses.
pub fn tail_message_id(raw: &str) -> Option<u64> {
    raw.trim()
        .rsplit('/')
        .next()
        .and_then(|value| value.parse::<u64>().ok())
}

/// Which message the tally reads.
///
/// With an explicit id or link, that message; otherwise the starter
/// message of the suggestion thread the command was run in (#88).
async fn tally_target(
    ctx: Context<'_>,
    requested: Option<String>,
) -> Result<serenity::all::MessageId, BotErr> {
    let invalid = || {
        BotErr::user(
            t!("reply.suggest.invalid_message").to_string(),
            crate::handlers::error::ErrorKind::InvalidValue,
        )
    };

    let Some(raw) = requested else {
        let indexed = ctx
            .data()
            .repositories
            .threads
            .find(
                &ctx.guild_id()
                    .map(|g| g.get().to_string())
                    .unwrap_or_default(),
                &ctx.channel_id().get().to_string(),
            )
            .await?
            .and_then(|thread| thread.starter_message_id)
            .ok_or_else(|| {
                BotErr::user(
                    t!("reply.suggest.no_thread").to_string(),
                    crate::handlers::error::ErrorKind::NotFound,
                )
            })?;

        return tail_message_id(&indexed)
            .map(serenity::all::MessageId::new)
            .ok_or_else(invalid);
    };

    tail_message_id(&raw)
        .map(serenity::all::MessageId::new)
        .ok_or_else(invalid)
}

/// Show the vote tally of a suggestion thread.
///
/// Without arguments the command resolves the current thread: the tally
/// reads the suggestion's starter message (#88). With an id, that message
/// is tallied directly.
#[poise::command(slash_command, guild_only)]
pub async fn tally(
    ctx: Context<'_>,
    #[description = "Message id (or link) of the suggestion"] message_id: Option<String>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;

    let target = tally_target(ctx, message_id).await?;

    let message = ctx.channel_id().message(ctx.http(), target).await?;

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
