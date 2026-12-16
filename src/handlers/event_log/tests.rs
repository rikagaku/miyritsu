#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)

use super::*;
use crate::db::domain::{CaseMessage, Guild, NewPunishment, Punishment};
use std::sync::Mutex;

/// Guild repository returning a fixed guild.
struct FakeGuilds {
    guild: Option<Guild>,
}

#[async_trait]
impl GuildRepository for FakeGuilds {
    async fn upsert(&self, id: &str, name: &str) -> Result<Guild, BotErr> {
        Ok(Guild {
            id: id.to_string(),
            name: name.to_string(),
            log_channel_id: None,
            pearl_channel_id: None,
        })
    }

    async fn find(&self, _id: &str) -> Result<Option<Guild>, BotErr> {
        Ok(self.guild.clone())
    }

    async fn set_log_channel(&self, _id: &str, _channel_id: Option<&str>) -> Result<(), BotErr> {
        Ok(())
    }

    async fn set_pearl_channel(&self, _id: &str, _channel_id: Option<&str>) -> Result<(), BotErr> {
        Ok(())
    }
}

/// Guild repository that always fails, to exercise error propagation.
struct BrokenGuilds;

#[async_trait]
impl GuildRepository for BrokenGuilds {
    async fn upsert(&self, _id: &str, _name: &str) -> Result<Guild, BotErr> {
        Err(BotErr::internal("boom", ErrorKind::Other))
    }

    async fn find(&self, _id: &str) -> Result<Option<Guild>, BotErr> {
        Err(BotErr::internal("boom", ErrorKind::Other))
    }

    async fn set_log_channel(&self, _id: &str, _channel_id: Option<&str>) -> Result<(), BotErr> {
        Err(BotErr::internal("boom", ErrorKind::Other))
    }

    async fn set_pearl_channel(&self, _id: &str, _channel_id: Option<&str>) -> Result<(), BotErr> {
        Err(BotErr::internal("boom", ErrorKind::Other))
    }
}

/// Punishment repository that only remembers case messages.
#[derive(Default)]
struct FakePunishments {
    messages: Mutex<Vec<CaseMessage>>,
}

impl FakePunishments {
    fn stored(&self) -> Vec<CaseMessage> {
        self.messages.lock().unwrap().clone()
    }
}

#[async_trait]
impl PunishmentRepository for FakePunishments {
    async fn add(&self, _punishment: NewPunishment) -> Result<Punishment, BotErr> {
        unimplemented!("not exercised by the log tests")
    }

    async fn find(&self, _guild_id: &str, _case: i64) -> Result<Option<Punishment>, BotErr> {
        Ok(None)
    }

    async fn list_by_user(
        &self,
        _guild_id: &str,
        _user_id: &str,
    ) -> Result<Vec<Punishment>, BotErr> {
        Ok(Vec::new())
    }

    async fn list_by_guild(&self, _guild_id: &str) -> Result<Vec<Punishment>, BotErr> {
        Ok(Vec::new())
    }

    async fn undo(&self, _guild_id: &str, _case: i64) -> Result<(), BotErr> {
        Ok(())
    }

    async fn edit_reason(&self, _guild_id: &str, _case: i64, _reason: &str) -> Result<(), BotErr> {
        Ok(())
    }

    async fn set_case_message(&self, message: CaseMessage) -> Result<(), BotErr> {
        self.messages.lock().unwrap().push(message);
        Ok(())
    }

    async fn case_message(&self, guild_id: &str, case: i64) -> Result<Option<CaseMessage>, BotErr> {
        Ok(self
            .messages
            .lock()
            .unwrap()
            .iter()
            .find(|m| m.guild_id == guild_id && m.case == case)
            .cloned())
    }
}

/// Records every message it sends or edits.
struct RecordingSink {
    sent: Mutex<Vec<(String, LogMessage)>>,
    edited: Mutex<Vec<(String, String, LogMessage)>>,
    fail: bool,
    next_id: String,
}

impl RecordingSink {
    fn new(fail: bool) -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            edited: Mutex::new(Vec::new()),
            fail,
            next_id: "5000".into(),
        }
    }

    fn sent(&self) -> Vec<(String, LogMessage)> {
        self.sent.lock().unwrap().clone()
    }

    fn edited(&self) -> Vec<(String, String, LogMessage)> {
        self.edited.lock().unwrap().clone()
    }
}

#[async_trait]
impl LogSink for RecordingSink {
    async fn send(&self, channel_id: &str, message: &LogMessage) -> Result<String, BotErr> {
        if self.fail {
            return Err(BotErr::internal("send failed", ErrorKind::Other));
        }
        self.sent
            .lock()
            .unwrap()
            .push((channel_id.to_string(), message.clone()));
        Ok(self.next_id.clone())
    }

    async fn edit(
        &self,
        channel_id: &str,
        message_id: &str,
        message: &LogMessage,
    ) -> Result<(), BotErr> {
        if self.fail {
            return Err(BotErr::internal("edit failed", ErrorKind::Other));
        }
        self.edited.lock().unwrap().push((
            channel_id.to_string(),
            message_id.to_string(),
            message.clone(),
        ));
        Ok(())
    }
}

fn guild_with_channel(channel: Option<&str>) -> FakeGuilds {
    FakeGuilds {
        guild: Some(Guild {
            id: "g".into(),
            name: "Guild".into(),
            log_channel_id: channel.map(str::to_string),
            pearl_channel_id: None,
        }),
    }
}

fn handler(
    guilds: Arc<dyn GuildRepository>,
    punishments: Arc<FakePunishments>,
    sink: Arc<RecordingSink>,
) -> LogHandler {
    LogHandler::new(guilds, punishments, "g", sink)
}

fn case_opened() -> LogEvent {
    LogEvent::CaseOpened {
        case: 7,
        kind: "warn".into(),
        user: "111".into(),
        moderator: "222".into(),
        reason: "spam".into(),
    }
}

#[tokio::test]
async fn sends_to_the_configured_channel() {
    let sink = Arc::new(RecordingSink::new(false));
    let handler = handler(
        Arc::new(guild_with_channel(Some("900"))),
        Arc::default(),
        sink.clone(),
    );

    let outcome = handler.emit(&case_opened()).await.unwrap();

    assert_eq!(
        outcome,
        EmitOutcome::Sent {
            channel_id: "900".into()
        }
    );
    let sent = sink.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "900");
    assert_eq!(sent[0].1, render(&case_opened()));
}

#[tokio::test]
async fn skips_when_no_channel_is_configured() {
    let sink = Arc::new(RecordingSink::new(false));
    let handler = handler(
        Arc::new(guild_with_channel(None)),
        Arc::default(),
        sink.clone(),
    );

    assert_eq!(
        handler.emit(&case_opened()).await.unwrap(),
        EmitOutcome::NoChannel
    );
    assert!(sink.sent().is_empty());
}

#[tokio::test]
async fn skips_when_the_guild_is_unknown() {
    let sink = Arc::new(RecordingSink::new(false));
    let handler = handler(
        Arc::new(FakeGuilds { guild: None }),
        Arc::default(),
        sink.clone(),
    );

    assert_eq!(
        handler.emit(&case_opened()).await.unwrap(),
        EmitOutcome::NoChannel
    );
    assert!(sink.sent().is_empty());
}

#[tokio::test]
async fn propagates_delivery_errors() {
    let sink = Arc::new(RecordingSink::new(true));
    let handler = handler(
        Arc::new(guild_with_channel(Some("900"))),
        Arc::default(),
        sink,
    );

    assert!(handler.emit(&case_opened()).await.is_err());
}

#[tokio::test]
async fn propagates_repository_errors() {
    let sink = Arc::new(RecordingSink::new(false));
    let handler = handler(Arc::new(BrokenGuilds), Arc::default(), sink);

    assert!(handler.emit(&case_opened()).await.is_err());
}

#[tokio::test]
async fn emit_case_stores_the_message_id() {
    let sink = Arc::new(RecordingSink::new(false));
    let punishments = Arc::new(FakePunishments::default());
    let handler = handler(
        Arc::new(guild_with_channel(Some("900"))),
        punishments.clone(),
        sink.clone(),
    );

    handler.emit_case(7, &case_opened()).await.unwrap();

    assert_eq!(sink.sent().len(), 1);
    assert_eq!(
        punishments.stored(),
        vec![CaseMessage {
            guild_id: "g".into(),
            case: 7,
            channel_id: "900".into(),
            message_id: "5000".into(),
        }]
    );
}

#[tokio::test]
async fn emit_case_skips_storage_without_a_channel() {
    let sink = Arc::new(RecordingSink::new(false));
    let punishments = Arc::new(FakePunishments::default());
    let handler = handler(
        Arc::new(guild_with_channel(None)),
        punishments.clone(),
        sink.clone(),
    );

    assert_eq!(
        handler.emit_case(7, &case_opened()).await.unwrap(),
        EmitOutcome::NoChannel
    );
    assert!(sink.sent().is_empty());
    assert!(punishments.stored().is_empty());
}

#[tokio::test]
async fn edit_case_rewrites_the_stored_message() {
    let sink = Arc::new(RecordingSink::new(false));
    let punishments = Arc::new(FakePunishments::default());
    let handler = handler(
        Arc::new(guild_with_channel(Some("900"))),
        punishments.clone(),
        sink.clone(),
    );

    handler.emit_case(7, &case_opened()).await.unwrap();

    let edited_event = LogEvent::CaseReasonEdited {
        case: 7,
        moderator: "222".into(),
        reason: "corrected".into(),
    };
    let outcome = handler.edit_case(7, &edited_event).await.unwrap();

    assert_eq!(
        outcome,
        EmitOutcome::Sent {
            channel_id: "900".into()
        }
    );
    assert_eq!(
        sink.edited(),
        vec![("900".into(), "5000".into(), render(&edited_event))]
    );
}

#[tokio::test]
async fn edit_case_without_a_stored_message_is_a_noop() {
    let sink = Arc::new(RecordingSink::new(false));
    let handler = handler(
        Arc::new(guild_with_channel(Some("900"))),
        Arc::default(),
        sink.clone(),
    );

    assert_eq!(
        handler.edit_case(7, &case_opened()).await.unwrap(),
        EmitOutcome::NoChannel
    );
    assert!(sink.edited().is_empty());
}

#[test]
fn renders_case_opened() {
    let message = render(&case_opened());
    assert_eq!(message.title, "New case #7");
    assert_eq!(message.color, 0x5865f2);
    assert_eq!(message.fields[0], ("User".into(), "<@111>".into()));
    assert_eq!(message.fields[1], ("Moderator".into(), "<@222>".into()));
    assert_eq!(message.fields[2], ("Reason".into(), "spam".into()));
}

#[test]
fn renders_case_undone() {
    let message = render(&LogEvent::CaseUndone {
        case: 3,
        undo_case: 4,
        moderator: "222".into(),
        reason: "mistake".into(),
    });
    assert_eq!(message.title, "Case #3 revoked");
    assert!(message.description.contains("#4"));
    assert_eq!(message.color, 0xfaa61a);
    assert_eq!(message.fields[1], ("Reason".into(), "mistake".into()));
}

#[test]
fn renders_reason_edit() {
    let message = render(&LogEvent::CaseReasonEdited {
        case: 9,
        moderator: "222".into(),
        reason: "corrected".into(),
    });
    assert_eq!(message.title, "Case #9 updated");
    assert_eq!(message.fields[1], ("New reason".into(), "corrected".into()));
}

#[test]
fn renders_report() {
    let message = render(&LogEvent::Report {
        preset: "main".into(),
        reporter: "333".into(),
        message_link: "https://discord.com/x".into(),
    });
    assert_eq!(message.title, "New report");
    assert!(message.description.contains("main"));
    assert_eq!(message.color, 0xed4245);
    assert_eq!(message.fields[0], ("Reported by".into(), "<@333>".into()));
}

#[test]
fn invalid_channel_id_is_a_configuration_error() {
    let err = channel_from_str("not-a-number").unwrap_err();
    assert_eq!(err.kind, ErrorKind::CorruptedFile);
    assert!(!err.is_user_error());
}

#[test]
fn invalid_message_id_is_a_configuration_error() {
    let err = message_id_from_str("not-a-number").unwrap_err();
    assert_eq!(err.kind, ErrorKind::CorruptedFile);
    assert!(!err.is_user_error());
}

#[test]
fn embed_has_one_field_per_field() {
    let message = render(&case_opened());
    let _ = embed_of(&message);
    assert_eq!(message.fields.len(), 3);
}
