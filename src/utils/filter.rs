use poise::serenity_prelude as serenity;
use regex::Regex;

use crate::handlers::error::{BotErr, BotError, ErrorKind, ErrorOrigin};

use super::{values::structs::ExtractedEmoji, verify};

/// Extract an emoji
///
/// It will return an struct that will separate
/// the name from a possible id (if it's a custom emoji)
/// and will remove the characters that Discord uses to
/// identify an emoji (`<,:,>`)
///
/// # Example
///
/// ```
/// let emoji = "<:emoji:123456789>".to_string();
/// let extracted_emoji = custom_emoji(&emoji).unwrap();
///
/// dbg!(extracted_emoji)
/// // {
/// //     is_custom: true,
/// //     name: "emoji",
/// //     id: Some("123456789"),
/// //}
/// ```
#[allow(dead_code)]
pub fn extract_emoji(emoji: &str) -> Result<ExtractedEmoji, BotErr> {
    let re = Regex::new(r"<:(\w+):(\d+)>|:(\w+):").unwrap();

    let emoji_kind = verify::get_emoji_format(emoji);

    if let Some(captures) = re.captures(emoji) {
        dbg!(re.captures(emoji));

        if let (Some(name), Some(id)) = (captures.get(1), captures.get(2)) {
            return Ok(ExtractedEmoji {
                is_custom: true,
                kind: emoji_kind,
                name: name.as_str().to_string(),
                id: Some(id.as_str().to_string()),
            });
        } else if let Some(name) = captures.get(3) {
            return Ok(ExtractedEmoji {
                is_custom: false,
                kind: emoji_kind,
                name: name.as_str().to_string(),
                id: None,
            });
        }
    }

    Err(BotError::new(
        t!("syntax.emoji.is_not").to_string(),
        ErrorKind::InvalidValue,
        ErrorOrigin::User,
    ))
}

/// Split a raw emoji string into the stored preset representation:
/// `(emoji, emoji_id, is_custom)`.
///
/// Custom emojis look like `<:name:123>`; unicode emojis are kept as-is.
pub fn split_emoji(raw: &str) -> (String, Option<String>, bool) {
    let custom = Regex::new(r"<a?:(\w+):(\d+)>").unwrap();

    if let Some(captures) = custom.captures(raw) {
        let id = captures.get(2).map(|m| m.as_str().to_string());
        return (raw.to_string(), id, true);
    }

    (raw.to_string(), None, false)
}

/// Turn a stored preset emoji back into a Discord reaction.
///
/// The shared reaction primitive of autoreport and autoemote (#77/#78):
/// both kinds of preset only differ in what reacting leads to, so the
/// construction lives here, used by the commands and the event router.
pub fn reaction_type(
    emoji: &str,
    emoji_id: Option<&str>,
    custom: bool,
) -> Option<serenity::all::ReactionType> {
    use serenity::all::ReactionType;

    if custom {
        let id = emoji_id?.parse().ok()?;
        // A custom emoji needs its name; fall back to a placeholder if absent.
        return Some(ReactionType::Custom {
            animated: false,
            id,
            name: Some(emoji.to_string()),
        });
    }

    Some(ReactionType::Unicode(emoji.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serenity::all::ReactionType;

    #[test]
    fn unicode_emoji_becomes_unicode_reaction() {
        let reaction = reaction_type("⭐", None, false).unwrap();
        assert!(matches!(reaction, ReactionType::Unicode(ref e) if e == "⭐"));
    }

    #[test]
    fn custom_emoji_requires_an_id() {
        assert!(reaction_type("name", None, true).is_none());
        let reaction = reaction_type("name", Some("123"), true).unwrap();
        match reaction {
            ReactionType::Custom { id, .. } => assert_eq!(id.get(), 123),
            _ => panic!("expected a custom reaction"),
        }
    }
}
