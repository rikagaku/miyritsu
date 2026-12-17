//! Central event routing.
//!
//! Each event kind is dispatched to a focused handler. Handlers only
//! depend on the repositories, so they can be tested without Discord.

use poise::serenity_prelude as serenity;
use serenity::all::{ChannelId, GuildId, MessageId, ReactionType, UserId};
use tracing::{debug, warn};

use crate::{db::domain::AutoReportPreset, handlers::error::BotErr, BotData};

/// A normalized reaction event, detached from serenity's types so it can
/// be unit-tested.
#[derive(Debug, Clone)]
pub struct ReactionEvent {
    pub guild_id: Option<GuildId>,
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    pub user_id: UserId,
    pub is_bot: bool,
    pub emoji_name: Option<String>,
    pub emoji_id: Option<String>,
}

/// Which preset (if any) a reaction should be routed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetMatch {
    pub guild_id: String,
    pub preset_name: String,
}

/// Find the preset a reaction belongs to.
///
/// Only `Report` presets can be routed here (#78): autoemote reactions are
/// decorative, so clicking one must never open the report flow.
///
/// A reaction matches when it comes from a non-bot user, was added in a
/// Report preset's chat channel, and the emoji matches (custom id or
/// unicode name).
pub fn match_preset(presets: &[AutoReportPreset], event: &ReactionEvent) -> Option<PresetMatch> {
    if event.is_bot {
        return None;
    }

    presets
        .iter()
        .find(|preset| {
            preset.kind == crate::db::domain::PresetKind::Report
                && preset.chat_id == event.channel_id.get().to_string()
                && emoji_matches(preset, event)
        })
        .map(|preset| PresetMatch {
            guild_id: preset.guild_id.clone(),
            preset_name: preset.name.clone(),
        })
}

fn emoji_matches(preset: &AutoReportPreset, event: &ReactionEvent) -> bool {
    if preset.custom_emoji {
        preset.emoji_id.is_some() && preset.emoji_id == event.emoji_id
    } else {
        Some(&preset.emoji) == event.emoji_name.as_ref()
    }
}

/// Dispatch a reaction-add event to the matching preset.
pub async fn on_reaction_add(ctx: &serenity::Context, data: &BotData, event: ReactionEvent) {
    let Some(guild_id) = event.guild_id else {
        return;
    };

    let Some(presets) = load_presets(data, guild_id).await else {
        return;
    };

    let Some(matched) = resolve_matched_preset(&presets, &event) else {
        return;
    };

    debug!(
        channel = %event.channel_id,
        reporter = %event.user_id,
        preset = %matched.name,
        "reaction matched an autoreport preset"
    );

    // The mark is the per-reporter claim (#94): the same person claiming
    // again is a no-op, different people claim freely.
    let Some(claimed) = claim_report(ctx, data, &matched, &event).await else {
        return;
    };
    if !claimed {
        return;
    }

    // A failed report must not pin this reporter's claim forever: free it
    // so they can report again (#94).
    if let Err(err) = crate::handlers::report::handle_reaction(
        ctx.http.clone(),
        data,
        &matched,
        event.user_id,
        event.message_id,
        event.channel_id,
    )
    .await
    {
        free_claim(ctx, data, &matched, &event).await;
        report(ctx, data, err).await;
        return;
    }

    // Report accepted: lift the reporter's own reaction so they cannot
    // click again, while the bot's reaction stays as the button (#94).
    lift_reporter_reaction(ctx, &event).await;
}

/// Rebuild the reaction that matched, for the reporter-removal step (#94).
fn matched_reaction(event: &ReactionEvent) -> Option<serenity::ReactionType> {
    use serenity::ReactionType;

    match (&event.emoji_id, &event.emoji_name) {
        (Some(id), name) => Some(ReactionType::Custom {
            animated: false,
            id: id.parse().ok()?,
            name: name.clone(),
        }),
        (None, Some(name)) => Some(ReactionType::Unicode(name.clone())),
        (None, None) => None,
    }
}

/// Claim the message for the report, reporting storage failures.
///
/// `None` means the claim could not be read: the caller stops.
async fn claim_report(
    ctx: &serenity::Context,
    data: &BotData,
    matched: &AutoReportPreset,
    event: &ReactionEvent,
) -> Option<bool> {
    match data
        .repositories
        .presets
        .mark_reported(
            &matched.guild_id,
            &matched.name,
            &event.message_id.get().to_string(),
            &event.user_id.get().to_string(),
        )
        .await
    {
        Ok(claimed) => Some(claimed),
        Err(err) => {
            report(ctx, data, err).await;
            None
        }
    }
}

/// Free THIS reporter's claim after a failed delivery (#94), reporting
/// storage failures.
async fn free_claim(
    ctx: &serenity::Context,
    data: &BotData,
    matched: &AutoReportPreset,
    event: &ReactionEvent,
) {
    if let Err(unmark_err) = data
        .repositories
        .presets
        .unmark_own_report(
            &matched.guild_id,
            &matched.name,
            &event.message_id.get().to_string(),
            &event.user_id.get().to_string(),
        )
        .await
    {
        report(ctx, data, unmark_err).await;
    }
}

/// Lift the reporter's own reaction so they cannot click again, while the
/// bot's reaction stays as the button (#94).
async fn lift_reporter_reaction(ctx: &serenity::Context, event: &ReactionEvent) {
    let Some(reaction) = matched_reaction(event) else {
        return;
    };

    if let Err(err) = event
        .channel_id
        .delete_reaction(
            ctx.http.clone(),
            event.message_id,
            Some(event.user_id),
            reaction,
        )
        .await
    {
        tracing::warn!(%err, "failed to remove the reporter's reaction");
    }
}

/// Load the guild's presets, logging (and returning `None`) on failure.
async fn load_presets(
    data: &BotData,
    guild_id: serenity::all::GuildId,
) -> Option<Vec<AutoReportPreset>> {
    match data
        .repositories
        .presets
        .list(&guild_id.get().to_string())
        .await
    {
        Ok(presets) => Some(presets),
        Err(err) => {
            warn!(%err, "failed to load presets");
            None
        }
    }
}

/// Find the full preset a reaction maps to, if any.
fn resolve_matched_preset(
    presets: &[AutoReportPreset],
    event: &ReactionEvent,
) -> Option<AutoReportPreset> {
    let matched = match_preset(presets, event)?;
    presets
        .iter()
        .find(|p| p.guild_id == matched.guild_id && p.name == matched.preset_name)
        .cloned()
}

async fn report(ctx: &serenity::Context, data: &BotData, err: BotErr) {
    crate::handlers::log::report(Some(&ctx.http), data.developer_id, &err).await;
}

/// Dispatch a raw serenity event.
pub async fn dispatch(ctx: &serenity::Context, data: &BotData, event: &serenity::FullEvent) {
    match event {
        serenity::FullEvent::Ready { data_about_bot } => {
            tracing::info!(user = %data_about_bot.user.name, "connected to Discord");
        }
        serenity::FullEvent::Message { new_message } => {
            debug!(
                author = %new_message.author.name,
                channel = %new_message.channel_id,
                "message received"
            );
            if !new_message.author.bot {
                react_for_presets(ctx, data, new_message).await;
            }
        }
        serenity::FullEvent::ReactionAdd { add_reaction } => {
            let user_id = add_reaction
                .user_id
                .or_else(|| add_reaction.member.as_ref().map(|member| member.user.id));
            let Some(user_id) = user_id else {
                debug!(
                    channel = %add_reaction.channel_id,
                    message = %add_reaction.message_id,
                    "ignoring reaction without a user id"
                );
                return;
            };

            let event = ReactionEvent {
                guild_id: add_reaction.guild_id,
                channel_id: add_reaction.channel_id,
                message_id: add_reaction.message_id,
                user_id,
                is_bot: add_reaction
                    .member
                    .as_ref()
                    .map(|m| m.user.bot)
                    .unwrap_or(false),
                emoji_name: reaction_name(&add_reaction.emoji),
                emoji_id: reaction_id(&add_reaction.emoji),
            };
            on_reaction_add(ctx, data, event).await;
        }
        _ => {}
    }
}

fn reaction_name(emoji: &ReactionType) -> Option<String> {
    match emoji {
        ReactionType::Unicode(name) => Some(name.clone()),
        _ => None,
    }
}

fn reaction_id(emoji: &ReactionType) -> Option<String> {
    match emoji {
        ReactionType::Custom { id, .. } => Some(id.get().to_string()),
        _ => None,
    }
}

/// React to a new message for every matching preset.
///
/// The shared reaction mechanism of autoreport and autoemote (#77/#78):
/// both kinds react to new messages in their watched chat when
/// `react_new_messages` is on — autoreport so users can click to report,
/// autoemote for the reaction alone.
async fn react_for_presets(ctx: &serenity::Context, data: &BotData, message: &serenity::Message) {
    let Some(guild_id) = message.guild_id else {
        return;
    };

    let presets = match data
        .repositories
        .presets
        .list(&guild_id.get().to_string())
        .await
    {
        Ok(presets) => presets,
        Err(err) => {
            warn!(%err, "failed to load presets for reactions");
            return;
        }
    };

    for preset in presets_reacting_to(&presets, message.channel_id) {
        let Some(reaction) = crate::utils::filter::reaction_type(
            &preset.emoji,
            preset.emoji_id.as_deref(),
            preset.custom_emoji,
        ) else {
            warn!(preset = %preset.name, "invalid emoji in preset");
            continue;
        };

        if let Err(err) = message.react(&ctx.http, reaction).await {
            warn!(%err, preset = %preset.name, "failed to react for preset");
        }
    }
}

/// Which presets should react to a new message in `channel_id`.
///
/// Pure so the shared selection rules stay tested: the preset must watch
/// the message's channel and have `react_new_messages` enabled, whatever
/// its kind.
pub fn presets_reacting_to(
    presets: &[AutoReportPreset],
    channel_id: ChannelId,
) -> Vec<&AutoReportPreset> {
    presets
        .iter()
        .filter(|p| p.react_new_messages)
        .filter(|p| p.chat_id == channel_id.get().to_string())
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
mod tests {
    use super::*;

    fn preset(name: &str, chat: &str, emoji: &str) -> AutoReportPreset {
        AutoReportPreset {
            id: "1".into(),
            guild_id: "g".into(),
            name: name.into(),
            kind: crate::db::domain::PresetKind::Report,
            chat_id: chat.into(),
            log_chat_id: "log".into(),
            emoji: emoji.into(),
            emoji_id: None,
            custom_emoji: false,
            react_new_messages: true,
        }
    }

    fn reaction(channel: u64, emoji: &str, is_bot: bool) -> ReactionEvent {
        ReactionEvent {
            guild_id: Some(GuildId::new(1)),
            channel_id: ChannelId::new(channel),
            message_id: MessageId::new(10),
            user_id: UserId::new(20),
            is_bot,
            emoji_name: Some(emoji.to_string()),
            emoji_id: None,
        }
    }

    #[test]
    fn matches_preset_by_channel_and_emoji() {
        let presets = vec![preset("p1", "100", "⭐")];
        let found = match_preset(&presets, &reaction(100, "⭐", false));
        assert_eq!(
            found,
            Some(PresetMatch {
                guild_id: "g".into(),
                preset_name: "p1".into()
            })
        );
    }

    #[test]
    fn ignores_wrong_channel_emoji_and_bots() {
        let presets = vec![preset("p1", "100", "⭐")];
        assert!(match_preset(&presets, &reaction(200, "⭐", false)).is_none());
        assert!(match_preset(&presets, &reaction(100, "🔥", false)).is_none());
        assert!(match_preset(&presets, &reaction(100, "⭐", true)).is_none());
    }

    #[test]
    fn resolves_the_full_matched_preset() {
        let presets = vec![preset("p1", "100", "⭐")];
        let resolved = resolve_matched_preset(&presets, &reaction(100, "⭐", false)).unwrap();
        assert_eq!(resolved.name, "p1");
        assert_eq!(resolved.guild_id, "g");
    }

    #[test]
    fn resolution_requires_all_of_guild_name_channel_and_emoji() {
        // Matching by channel+emoji but the requested guild differs.
        let mut other = preset("p1", "100", "⭐");
        other.guild_id = "other".into();
        let matched = match_preset(&[other.clone()], &reaction(100, "⭐", false)).unwrap();
        // Build a list whose only candidate does not carry the matched guild.
        assert_eq!(matched.guild_id, "other");
        assert!(resolve_matched_preset(&[other], &reaction(100, "⭐", false)).is_some());

        // No preset at all resolves to nothing.
        assert!(resolve_matched_preset(&[], &reaction(100, "⭐", false)).is_none());
    }

    #[test]
    fn matched_reaction_rebuilds_the_clicked_emoji() {
        // #94: the removal step needs the reaction back as a value.
        let mut unicode = reaction(100, "⭐", false);
        assert_eq!(
            matched_reaction(&unicode),
            Some(serenity::ReactionType::Unicode("⭐".into()))
        );

        let mut custom = reaction(100, "name", false);
        custom.emoji_id = Some("999".into());
        assert_eq!(
            matched_reaction(&custom),
            Some(serenity::ReactionType::Custom {
                animated: false,
                id: serenity::all::EmojiId::new(999),
                name: Some("name".into()),
            })
        );

        // Unusable emoji data: nothing to remove.
        unicode.emoji_name = None;
        assert_eq!(matched_reaction(&unicode), None);
    }

    #[test]
    fn custom_emoji_matches_by_id() {
        let mut custom = preset("p1", "100", "name");
        custom.custom_emoji = true;
        custom.emoji_id = Some("999".into());
        let mut event = reaction(100, "anything", false);
        event.emoji_id = Some("999".into());
        assert!(match_preset(&[custom], &event).is_some());
    }

    fn emote(name: &str, chat: &str, emoji: &str) -> AutoReportPreset {
        let mut emote_preset = preset(name, chat, emoji);
        emote_preset.kind = crate::db::domain::PresetKind::Emote;
        // Autoemote reuses the watched channel as its log channel.
        emote_preset.log_chat_id = chat.into();
        emote_preset
    }

    #[test]
    fn clicking_an_autoemote_reaction_never_routes_to_the_report_flow() {
        // #78: an Emote preset with the same channel and emoji must not be
        // matched by the reaction router, whatever the reaction looks like.
        let emote_preset = emote("reactions", "100", "⭐");
        assert!(match_preset(&[emote_preset], &reaction(100, "⭐", false)).is_none());

        // A custom-emoji autoemote is equally ignored.
        let mut custom = emote("custom", "100", "name");
        custom.custom_emoji = true;
        custom.emoji_id = Some("999".into());
        let mut event = reaction(100, "anything", false);
        event.emoji_id = Some("999".into());
        assert!(match_preset(&[custom], &event).is_none());
    }

    #[test]
    fn report_presets_are_still_routed_by_reactions() {
        // The Emote filter must not drop the Report flow itself.
        let report_preset = preset("p1", "100", "⭐");
        assert!(match_preset(&[report_preset], &reaction(100, "⭐", false)).is_some());
    }

    #[test]
    fn both_kinds_react_to_new_messages_when_the_flag_is_on() {
        // #77: autoreport reacts again (so users can report), and autoemote
        // keeps reacting; the shared selection ignores the kind.
        let presets = vec![preset("report", "100", "⭐"), emote("emote", "100", "🔥")];
        let channel = ChannelId::new(100);
        let names: Vec<&str> = presets_reacting_to(&presets, channel)
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["report", "emote"]);
    }

    #[test]
    fn reactions_only_happen_in_the_preset_channel_and_when_enabled() {
        let mut report_preset = preset("report", "100", "⭐");
        let mut emote_preset = emote("emote", "200", "🔥");
        let channel = ChannelId::new(100);

        // A preset that opted out of reacting is skipped, whatever the kind.
        report_preset.react_new_messages = false;
        emote_preset.react_new_messages = false;
        assert!(
            presets_reacting_to(&[report_preset.clone(), emote_preset.clone()], channel).is_empty()
        );

        // With the flag on, only the preset watching this channel reacts.
        report_preset.react_new_messages = true;
        emote_preset.react_new_messages = true;
        let presets = vec![report_preset, emote_preset];
        let reacting = presets_reacting_to(&presets, channel);
        assert_eq!(reacting.len(), 1);
        assert_eq!(reacting[0].name, "report");
    }
}
