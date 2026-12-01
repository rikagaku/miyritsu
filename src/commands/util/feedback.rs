use crate::{
    handlers::{error::BotErr, feedback::FeedbackHandler},
    Context,
};

/// Send feedback about the bot to its developers.
///
/// Works both in servers and in DMs, so it is not `guild_only`.
#[poise::command(slash_command)]
pub async fn feedback(
    ctx: Context<'_>,
    #[description = "Your feedback (at least 3 characters)"] message: String,
    #[description = "Hide the reply?"] ephemeral: Option<bool>,
) -> Result<(), BotErr> {
    // In a server, defer ephemerally by default; in DMs the same call works.
    if ephemeral.is_none() || ephemeral.unwrap_or(true) {
        let _ = ctx.defer_ephemeral().await;
    } else {
        let _ = ctx.defer().await;
    }

    let handler = FeedbackHandler::new(ctx.data().repositories.feedback.clone());

    let guild_id = ctx.guild_id().map(|id| id.get().to_string());
    let guild_name = match ctx.guild() {
        Some(guild) => Some(guild.name.clone()),
        None => None,
    };

    let stored = handler
        .submit(
            guild_id,
            ctx.author().id.get().to_string(),
            &message,
            ctx.created_at().to_utc(),
        )
        .await?;

    handler
        .forward(
            ctx.serenity_context().http.as_ref(),
            ctx.data().developer_id,
            &stored,
            guild_name.as_deref(),
        )
        .await;

    ctx.say(t!("reply.feedback.thanks")).await?;

    Ok(())
}
