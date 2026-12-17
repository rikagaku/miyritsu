#![cfg(test)]
#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
//! PunishmentHandler tests over an in-memory repository: the thin domain
//! service is exercised end to end without a gateway.

use std::sync::Mutex;

use async_trait::async_trait;
use chrono::Utc;

use crate::db::domain::{CaseMessage, NewPunishment, Punishment, PunishmentType};
use crate::db::repository::PunishmentRepository;
use crate::handlers::error::BotErr;
use crate::handlers::punishment::PunishmentHandler;

/// In-memory punishment repository.
#[derive(Default)]
struct FakePunishments {
    stored: Mutex<Vec<Punishment>>,
    next_case: Mutex<i64>,
}

#[async_trait]
impl PunishmentRepository for FakePunishments {
    async fn add(&self, punishment: NewPunishment) -> Result<Punishment, BotErr> {
        let mut next = self.next_case.lock().unwrap();
        *next += 1;
        let stored = Punishment {
            case: *next,
            guild_id: punishment.guild_id,
            user_id: punishment.user_id,
            moderator_id: punishment.moderator_id,
            kind: punishment.kind,
            reason: punishment.reason,
            created_at: punishment.created_at,
            expires_at: punishment.expires_at,
            undone: false,
        };
        self.stored.lock().unwrap().push(stored.clone());
        Ok(stored)
    }

    async fn find(&self, guild_id: &str, case: i64) -> Result<Option<Punishment>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.guild_id == guild_id && p.case == case)
            .cloned())
    }

    async fn list_by_user(&self, guild_id: &str, user_id: &str) -> Result<Vec<Punishment>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.guild_id == guild_id && p.user_id == user_id)
            .cloned()
            .collect())
    }

    async fn list_by_guild(&self, guild_id: &str) -> Result<Vec<Punishment>, BotErr> {
        Ok(self
            .stored
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.guild_id == guild_id)
            .cloned()
            .collect())
    }

    async fn undo(&self, guild_id: &str, case: i64) -> Result<(), BotErr> {
        let mut stored = self.stored.lock().unwrap();
        if let Some(p) = stored
            .iter_mut()
            .find(|p| p.guild_id == guild_id && p.case == case)
        {
            p.undone = true;
        }
        Ok(())
    }

    async fn edit_reason(&self, guild_id: &str, case: i64, reason: &str) -> Result<(), BotErr> {
        let mut stored = self.stored.lock().unwrap();
        if let Some(p) = stored
            .iter_mut()
            .find(|p| p.guild_id == guild_id && p.case == case)
        {
            p.reason = reason.to_string();
        }
        Ok(())
    }

    async fn set_case_message(&self, _message: CaseMessage) -> Result<(), BotErr> {
        Ok(())
    }

    async fn case_message(
        &self,
        _guild_id: &str,
        _case: i64,
    ) -> Result<Option<CaseMessage>, BotErr> {
        Ok(None)
    }
}

fn handler() -> PunishmentHandler {
    PunishmentHandler::new(
        serenity::all::GuildId::new(1),
        std::sync::Arc::new(FakePunishments::default()),
    )
}

#[tokio::test]
async fn add_records_a_case_scoped_to_the_guild() {
    let h = handler();
    let now = Utc::now();

    let case = h
        .add(
            serenity::all::UserId::new(7),
            serenity::all::UserId::new(9),
            PunishmentType::Warn,
            "spam".into(),
            now,
            now,
        )
        .await
        .unwrap();

    assert_eq!(case.case, 1);
    assert_eq!(case.user_id, "7");
    assert_eq!(case.moderator_id, "9");
    assert_eq!(case.kind, PunishmentType::Warn);
    assert!(!case.undone);
}

#[tokio::test]
async fn find_and_listings_filter_by_guild_and_user() {
    let h = handler();
    let now = Utc::now();

    let opened = h
        .add(
            serenity::all::UserId::new(7),
            serenity::all::UserId::new(9),
            PunishmentType::Ban,
            "raid".into(),
            now,
            now,
        )
        .await
        .unwrap();

    assert!(h.find(opened.case).await.unwrap().is_some());
    assert_eq!(h.find(999).await.unwrap(), None);

    // The user listing carries the case; the guild listing too.
    assert_eq!(
        h.list_by_user(serenity::all::UserId::new(7))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        h.list_by_user(serenity::all::UserId::new(8))
            .await
            .unwrap()
            .len(),
        0
    );
    assert_eq!(h.list_by_guild().await.unwrap().len(), 1);
}

#[tokio::test]
async fn undo_marks_and_edit_reason_changes_the_reason() {
    let h = handler();
    let now = Utc::now();

    let opened = h
        .add(
            serenity::all::UserId::new(7),
            serenity::all::UserId::new(9),
            PunishmentType::Mute,
            "temporary".into(),
            now,
            now,
        )
        .await
        .unwrap();

    h.undo(opened.case).await.unwrap();
    assert!(h.find(opened.case).await.unwrap().unwrap().undone);

    h.edit_reason(opened.case, "revised").await.unwrap();
    let stored = h.find(opened.case).await.unwrap().unwrap();
    assert_eq!(stored.reason, "revised");
    assert!(stored.undone);
}
