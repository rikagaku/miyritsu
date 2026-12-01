use poise::serenity_prelude as serenity;

use crate::{
    db::domain::NewThread,
    handlers::{error::BotErr, topcase::TopcaseHandler},
    utils::matchs,
    Context,
};

async fn handler(ctx: Context<'_>) -> Result<TopcaseHandler, BotErr> {
    let error_msg = t!("use.command.only_server").to_string();
    let guild_id = matchs::required_guild_id(&ctx, &error_msg).await?;
    Ok(TopcaseHandler::new(
        ctx.data().repositories.threads.clone(),
        ctx.data().repositories.case_topics.clone(),
        guild_id.get().to_string(),
    ))
}

/// Manage topcases: one forum thread per moderation topic.
#[poise::command(
    slash_command,
    guild_only,
    subcommands("open", "view", "rename", "assign", "archive", "lock", "list")
)]
pub async fn topcase(_ctx: Context<'_>) -> Result<(), BotErr> {
    Ok(())
}

/// Open a topcase thread for a topic.
#[poise::command(slash_command, guild_only, required_permissions = "MODERATE_MEMBERS")]
pub async fn open(
    ctx: Context<'_>,
    #[description = "Forum channel that hosts the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug (lowercase, digits, dashes)"] topic: String,
    #[description = "Thread title"] title: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let now = ctx.created_at().to_utc();
    let thread = NewThread {
        guild_id: ctx
            .guild_id()
            .map(|g| g.get().to_string())
            .unwrap_or_default(),
        channel_id: forum.id.get().to_string(),
        // The Discord thread id is created by Discord; the index records it
        // once the thread exists. Here it is keyed by the topic until then.
        thread_id: format!("{}-{}", forum.id.get(), topic),
        name: title,
        starter_message_id: None,
        owner_id: ctx.author().id.get().to_string(),
        tags: Vec::new(),
        created_at: now,
    };

    let created = handler
        .open(&forum.id.get().to_string(), &topic, thread)
        .await?;

    ctx.say(t!(
        "reply.topcase.opened",
        topic = topic,
        thread = created.thread.name
    ))
    .await?;

    Ok(())
}

/// Show a topic and its cases.
#[poise::command(slash_command, guild_only)]
pub async fn view(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    match handler.view(&channel_id, &topic).await? {
        Some(topcase) => {
            let digest = crate::handlers::topcase::render_digest(&topic, &topcase.cases);
            ctx.say(digest).await?;
        }
        None => {
            ctx.say(t!("reply.topcase.not_found", topic = topic))
                .await?;
        }
    }

    Ok(())
}

/// Attach a case to a topic.
#[poise::command(slash_command, guild_only, required_permissions = "MODERATE_MEMBERS")]
pub async fn assign(
    ctx: Context<'_>,
    #[description = "Case number"] case: i64,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    handler.assign_case(case, &topic).await?;
    ctx.say(t!("reply.topcase.assigned", case = case, topic = topic))
        .await?;

    Ok(())
}

/// Rename a topcase thread.
#[poise::command(slash_command, guild_only, required_permissions = "MODERATE_MEMBERS")]
pub async fn rename(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "New thread title"] title: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    if handler.rename(&channel_id, &topic, &title).await?.is_some() {
        ctx.say(t!("reply.topcase.renamed", topic = topic, title = title))
            .await?;
    } else {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
    }

    Ok(())
}

/// Archive a topcase.
#[poise::command(slash_command, guild_only, required_permissions = "MODERATE_MEMBERS")]
pub async fn archive(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    if handler.archive(&channel_id, &topic).await?.is_some() {
        ctx.say(t!("reply.topcase.archived", topic = topic)).await?;
    } else {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
    }

    Ok(())
}

/// Lock a topcase.
#[poise::command(slash_command, guild_only, required_permissions = "MODERATE_MEMBERS")]
pub async fn lock(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    if handler.lock(&channel_id, &topic).await?.is_some() {
        ctx.say(t!("reply.topcase.locked", topic = topic)).await?;
    } else {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
    }

    Ok(())
}

/// List the topics that have a topcase.
#[poise::command(slash_command, guild_only)]
pub async fn list(
    ctx: Context<'_>,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let topics = handler.list_topics().await?;
    if topics.is_empty() {
        ctx.say(t!("reply.topcase.none")).await?;
    } else {
        let body = topics
            .iter()
            .map(|topic| format!("- `{topic}`"))
            .collect::<Vec<_>>()
            .join("\n");
        ctx.say(t!("reply.topcase.list", topics = body)).await?;
    }

    Ok(())
}
