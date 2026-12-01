use crate::{
    handlers::{error::BotErr, log},
    BotData,
};

/// Central poise error hook: reports to the log, the developer DM, and the user.
pub async fn handle(error: poise::FrameworkError<'_, BotData, BotErr>) {
    match error {
        poise::FrameworkError::Command { error, ctx, .. } => {
            log::report(
                Some(ctx.serenity_context().http.as_ref()),
                ctx.data().developer_id,
                &error,
            )
            .await;

            let message = if error.is_user_error() {
                error.message.clone()
            } else {
                t!("reply.internal_error").to_string()
            };

            let _ = ctx.say(message).await;
        }
        poise::FrameworkError::Setup { error, .. } => {
            tracing::error!(%error, "framework setup failed");
        }
        other => {
            if let Err(err) = poise::builtins::on_error(other).await {
                let wrapped = BotErr::new(
                    err.to_string(),
                    crate::handlers::error::ErrorKind::Other,
                    crate::handlers::error::ErrorOrigin::Internal,
                );
                log::report(None, None, &wrapped).await;
            }
        }
    }
}
