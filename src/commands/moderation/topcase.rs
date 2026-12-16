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
///
/// The thread is created on Discord as a forum post and then indexed with
/// its real id (#88); the starter message carries the topic so the post is
/// readable on its own.
#[poise::command(slash_command, guild_only)]
pub async fn open(
    ctx: Context<'_>,
    #[description = "Forum channel that hosts the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug (lowercase, digits, dashes)"] topic: String,
    #[description = "Thread title"] title: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    require_forum(&forum).await?;

    let now = ctx.created_at().to_utc();
    let thread = crate::handlers::thread::validate_name(&title)?;

    // Discord side first: a failure here must not leave an index entry.
    let created = forum
        .id
        .create_forum_post(
            ctx.serenity_context(),
            serenity::CreateForumPost::new(
                thread.clone(),
                serenity::CreateMessage::new()
                    .content(t!("topcase.thread_body", topic = topic).to_string()),
            ),
        )
        .await?;
    let starter = created.last_message_id.map(|id| id.get().to_string());

    let indexed = handler
        .open(
            &forum.id.get().to_string(),
            &topic,
            NewThread {
                guild_id: ctx
                    .guild_id()
                    .map(|g| g.get().to_string())
                    .unwrap_or_default(),
                channel_id: forum.id.get().to_string(),
                thread_id: created.id.get().to_string(),
                name: thread,
                starter_message_id: starter,
                owner_id: ctx.author().id.get().to_string(),
                tags: Vec::new(),
                created_at: now,
            },
        )
        .await?;

    ctx.say(t!(
        "reply.topcase.opened",
        topic = topic,
        thread = indexed.thread.name
    ))
    .await?;

    Ok(())
}

/// A Discord-side edit before the index changes: the index stays truthful
/// (#88). `None` means the topcase does not exist.
async fn edit_on_discord(
    ctx: Context<'_>,
    forum: &serenity::GuildChannel,
    topic: &str,
    edit: impl FnOnce(serenity::EditThread) -> serenity::EditThread,
) -> Result<bool, BotErr> {
    let handler = handler(ctx).await?;
    let Some(topcase) = handler.view(&forum.id.get().to_string(), topic).await? else {
        return Ok(false);
    };

    let thread_id =
        serenity::ChannelId::new(topcase.thread.thread_id.parse::<u64>().map_err(|_| {
            BotErr::user(
                t!("error.pearl.invalid_channel").to_string(),
                crate::handlers::error::ErrorKind::CorruptedFile,
            )
        })?);
    thread_id
        .edit_thread(ctx.serenity_context(), edit(serenity::EditThread::new()))
        .await?;

    Ok(true)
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
#[poise::command(slash_command, guild_only)]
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
#[poise::command(slash_command, guild_only)]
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
    // Discord side first (#88); the index follows only on success.
    if !edit_on_discord(ctx, &forum, &topic, |edit| edit.name(title.clone())).await? {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
        return Ok(());
    }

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
#[poise::command(slash_command, guild_only)]
pub async fn archive(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    // Discord side first (#88).
    if !edit_on_discord(ctx, &forum, &topic, |edit| edit.archived(true)).await? {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
        return Ok(());
    }

    if handler.archive(&channel_id, &topic).await?.is_some() {
        ctx.say(t!("reply.topcase.archived", topic = topic)).await?;
    } else {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
    }

    Ok(())
}

/// Lock a topcase.
#[poise::command(slash_command, guild_only)]
pub async fn lock(
    ctx: Context<'_>,
    #[description = "Forum channel hosting the topcase"] forum: serenity::GuildChannel,
    #[description = "Topic slug"] topic: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    matchs::ephemeral(&ctx, ephemeral).await?;
    let handler = handler(ctx).await?;

    let channel_id = forum.id.get().to_string();
    // Discord side first (#88).
    if !edit_on_discord(ctx, &forum, &topic, |edit| edit.locked(true)).await? {
        ctx.say(t!("reply.topcase.not_found", topic = topic))
            .await?;
        return Ok(());
    }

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
