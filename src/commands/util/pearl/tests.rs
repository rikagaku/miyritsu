#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use poise::serenity_prelude::all::{Attachment, MessageId, User, UserId};
use poise::serenity_prelude::model::channel::Message;

fn message(content: &str, bot: bool) -> Message {
    let mut user = User::default();
    user.id = UserId::new(7);
    user.bot = bot;

    let mut message = Message::default();
    message.id = MessageId::new(10);
    message.channel_id = ChannelId::new(100);
    message.guild_id = Some(poise::serenity_prelude::all::GuildId::new(1));
    message.author = user;
    message.content = content.into();
    message
}

fn attachment(filename: &str, content_type: Option<&str>) -> Attachment {
    // `Attachment` is non-exhaustive and has no constructor; build it from
    // the Discord JSON shape instead.
    let json = serde_json::json!({
        "id": "1",
        "filename": filename,
        "size": 1,
        "url": format!("https://cdn.example/{filename}"),
        "proxy_url": format!("https://proxy.example/{filename}"),
        "content_type": content_type,
    });
    serde_json::from_value(json).expect("valid attachment json")
}

#[test]
fn empty_and_blank_messages_are_not_pearls() {
    assert!(is_candidate("a meme"));
    assert!(!is_candidate(""));
    assert!(!is_candidate("   "));
}

#[test]
fn pick_index_handles_every_length() {
    assert_eq!(pick_index(0, 42), None);
    assert_eq!(pick_index(1, 42), Some(0));
    assert_eq!(pick_index(3, 4), Some(1));
    // The seed wraps around the list length.
    assert_eq!(pick_index(3, 10), Some(1));
}

#[test]
fn choose_never_repeats_the_last_pearl_when_an_alternative_exists() {
    let candidates = vec!["a", "b", "c"];
    // Seed 0 picks index 0; the last shown was 0, so it moves to 1.
    assert_eq!(choose(&candidates, 0, Some(0)), Some(&"b"));
    // A different seed that is not the last stays put.
    assert_eq!(choose(&candidates, 1, Some(0)), Some(&"b"));
}

#[test]
fn choose_repeats_ok_when_the_seed_differs_from_the_last_index() {
    // Boundary: `Some(index) == last_shown` only advances when equal.
    let candidates = vec!["a", "b", "c"];
    assert_eq!(choose(&candidates, 1, Some(1)), Some(&"c"));
    assert_eq!(choose(&candidates, 1, Some(2)), Some(&"b"));
}

#[test]
fn choose_allows_the_only_candidate_to_repeat() {
    let candidates = vec!["only"];
    assert_eq!(choose(&candidates, 0, Some(0)), Some(&"only"));
}

#[test]
fn choose_of_nothing_is_none() {
    let empty: Vec<&str> = Vec::new();
    assert_eq!(choose(&empty, 3, None), None);
}

#[test]
fn image_detection_uses_content_type_and_extension() {
    let mut with_png = message("look", false);
    with_png.attachments = vec![attachment("a.PNG", None)];
    assert_eq!(
        image_of(std::slice::from_ref(&with_png)).as_deref(),
        Some("https://cdn.example/a.PNG")
    );

    let mut with_gif = message("look", false);
    with_gif.attachments = vec![attachment("a.bin", Some("image/gif"))];
    assert!(image_of(std::slice::from_ref(&with_gif)).is_some());

    let mut text_file = message("look", false);
    text_file.attachments = vec![attachment("notes.txt", Some("text/plain"))];
    assert_eq!(image_of(std::slice::from_ref(&text_file)), None);
}

#[test]
fn embed_carries_content_author_and_link() {
    let mut msg = message("old meme", false);
    msg.attachments = vec![attachment("meme.png", Some("image/png"))];

    let json = serde_json::to_value(pearl_embed(&msg)).unwrap();
    assert_eq!(json["description"], "old meme");
    assert_eq!(json["image"]["url"], "https://cdn.example/meme.png");
    let fields = json["fields"].as_array().unwrap();
    assert!(fields.iter().any(|f| f["name"] == "Author"));
    assert!(fields.iter().any(|f| f["name"] == "Jump"));

    // A bot message can still be rendered; filtering happens before this.
    let bot = message("notice", true);
    let _ = pearl_embed(&bot);
}
