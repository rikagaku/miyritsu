#![cfg(test)]
#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
use super::*;

#[test]
fn reason_is_trimmed_and_limited() {
    assert_eq!(
        ReportData::sanitized_reason(Some("  spam  ".into())),
        Some("spam".into())
    );
    assert_eq!(ReportData::sanitized_reason(Some("   ".into())), None);
    assert_eq!(ReportData::sanitized_reason(None), None);

    let long = "x".repeat(MAX_REASON_LEN + 50);
    let result = ReportData::sanitized_reason(Some(long)).unwrap();
    assert_eq!(result.chars().count(), MAX_REASON_LEN);
}

fn data(reason: Option<&str>) -> ReportData {
    ReportData {
        reported_user_name: "spammer".into(),
        reported_user_id: "777".into(),
        reported_user_avatar: None,
        reporter_id: "7".into(),
        reporter_name: Some("deleter".into()),
        message_link: "https://discord.com/channels/1/2/3".into(),
        reason: reason.map(str::to_string),
        attachment_url: None,
        created_at: chrono::Utc::now(),
    }
}

#[test]
fn report_embed_carries_the_report_fields() {
    // #95: the v1 layout - reported user as the author, summary
    // description with the clickable shortcut, mention+id fields,
    // counter, footer, red sidebar.
    let mut with_avatar = data(None);
    with_avatar.reported_user_avatar = Some("https://cdn.example/a.png".into());
    let json = serde_json::to_value(report_embed(&with_avatar, 1)).unwrap();

    assert_eq!(json["title"], "Report");
    assert_eq!(json["color"], 0xed4245);
    assert_eq!(json["author"]["name"], "spammer");
    assert_eq!(json["author"]["icon_url"], "https://cdn.example/a.png");
    assert_eq!(json["thumbnail"]["url"], "https://cdn.example/a.png");
    assert!(json["description"].as_str().unwrap().contains("<@777>"));
    assert!(json["description"]
        .as_str()
        .unwrap()
        .contains("https://discord.com/channels/1/2/3"));

    let fields = json["fields"].as_array().unwrap();
    assert!(fields
        .iter()
        .any(|f| f["name"] == "Reported User" && f["value"] == "<@777> (777)"));
    assert!(fields
        .iter()
        .any(|f| f["name"] == "Reporter" && f["value"] == "<@7> (7)"));
    assert!(fields
        .iter()
        .any(|f| f["name"] == "Reports" && f["value"] == "1"));
    assert!(!fields.iter().any(|f| f["name"] == "Reason"));
}

#[test]
fn report_embed_omits_the_author_avatar_when_unknown() {
    let json = serde_json::to_value(report_embed(&data(None), 1)).unwrap();
    assert!(json.get("author").is_none() || json["author"]["icon_url"].is_null());
}

#[test]
fn report_embed_includes_the_reason_when_given() {
    let json = serde_json::to_value(report_embed(&data(Some("rude")), 1)).unwrap();
    let fields = json["fields"].as_array().unwrap();
    assert!(fields
        .iter()
        .any(|f| f["name"] == "Reason" && f["value"] == "rude"));
}

#[test]
fn report_embed_counts_the_reports() {
    // #94: the counter grows with each distinct reporter.
    let json = serde_json::to_value(report_embed(&data(None), 3)).unwrap();
    let fields = json["fields"].as_array().unwrap();
    assert!(fields
        .iter()
        .any(|f| f["name"] == "Reports" && f["value"] == "3"));
}

#[test]
fn report_embed_names_the_reporter_in_the_footer() {
    let json = serde_json::to_value(report_embed(&data(None), 1)).unwrap();
    assert!(json["footer"]["text"]
        .as_str()
        .unwrap()
        .contains("@deleter"));

    // Without a fetched name, the id stands in.
    let mut unnamed = data(None);
    unnamed.reporter_name = None;
    let json = serde_json::to_value(report_embed(&unnamed, 1)).unwrap();
    assert!(json["footer"]["text"].as_str().unwrap().contains("@7"));
}

#[test]
fn prompt_mentions_the_user_and_limit() {
    let prompt = reason_prompt("someone");
    assert!(prompt.contains("someone"));
    assert!(prompt.contains(&MAX_REASON_LEN.to_string()));
}

#[test]
fn parses_stored_guild_ids() {
    assert_eq!(guild_id_from("42").map(|id| id.get()), Some(42));
    assert_eq!(guild_id_from("not-a-number"), None);
    assert_eq!(guild_id_from(""), None);
}

fn dm_message(id: u64, author: UserId, content: &str) -> serenity::Message {
    let mut message = serenity::Message::default();
    message.id = MessageId::new(id);
    // `User` is non-exhaustive; build it from its Discord JSON shape.
    message.author = serde_json::from_value(serde_json::json!({
        "id": author.get().to_string(),
        "username": "user",
        "discriminator": "0",
    }))
    .expect("valid user json");
    message.content = content.into();
    message
}

fn dm_user() -> UserId {
    UserId::new(7)
}

#[test]
fn the_first_reply_is_taken_even_before_the_first_poll() {
    // #79: the waiter used to mark the newest author message as
    // "seen" on the first pass, so a quick reply was swallowed and
    // only a SECOND message was ever accepted.
    let reply = dm_message(30, dm_user(), "the reason");
    let after = Some(MessageId::new(20)); // the prompt baseline

    assert_eq!(
        first_reply_after(&[reply], dm_user(), after).as_deref(),
        Some("the reason")
    );
}

#[test]
fn older_conversation_messages_are_never_taken_as_the_reason() {
    // #79: the old waiter returned the second-newest author message,
    // which could be from a previous conversation (it went to the logs
    // as a "reason").
    let messages = vec![
        dm_message(50, dm_user(), "the reason"), // the actual reply
        dm_message(40, dm_user(), "old chat"),   // previous conversation
        dm_message(30, dm_user(), "older chat"), // previous conversation
    ];
    let after = Some(MessageId::new(45)); // newer than the old chat

    assert_eq!(
        first_reply_after(&messages, dm_user(), after).as_deref(),
        Some("the reason")
    );
}

#[test]
fn only_messages_newer_than_the_baseline_count() {
    let messages = vec![dm_message(10, dm_user(), "before the prompt")];

    // Strictly newer: the baseline itself is excluded.
    assert_eq!(
        first_reply_after(&messages, dm_user(), Some(MessageId::new(10))),
        None
    );

    // Without a baseline (fetch failed), the next message counts.
    assert_eq!(
        first_reply_after(&messages, dm_user(), None).as_deref(),
        Some("before the prompt")
    );
}

#[test]
fn the_prompt_and_other_people_are_not_replies() {
    let reporter = dm_user();
    let messages = vec![
        dm_message(20, UserId::new(9), "someone else's message"),
        dm_message(15, UserId::new(1), "the bot's prompt"),
    ];
    assert_eq!(
        first_reply_after(&messages, reporter, Some(MessageId::new(10))),
        None
    );
}

#[test]
fn no_reply_yet_is_none() {
    assert_eq!(
        first_reply_after(&[], dm_user(), Some(MessageId::new(1))),
        None
    );
}

#[test]
fn the_feedback_text_resolves() {
    // #80: the confirmation must be localized, never the raw key.
    let feedback = report_feedback();
    assert!(!feedback.contains("report.sent"), "{feedback}");
    assert!(feedback.contains("staff"), "{feedback}");
}
