#![allow(clippy::unwrap_used)] // tests may unwrap: a panic fails the test, not the service (#83)
#![cfg(test)]

use crate::db::domain::PunishmentType;

#[test]
fn every_punishment_has_an_inverse() {
    assert_eq!(PunishmentType::Kick.undo(), Some(PunishmentType::Unkick));
    assert_eq!(PunishmentType::Warn.undo(), Some(PunishmentType::Unwarn));
    assert_eq!(PunishmentType::Mute.undo(), Some(PunishmentType::Unmute));
    assert_eq!(PunishmentType::Ban.undo(), Some(PunishmentType::Unban));
}

#[test]
fn undoing_an_undo_is_rejected() {
    assert_eq!(PunishmentType::Unkick.undo(), None);
    assert_eq!(PunishmentType::Unwarn.undo(), None);
    assert_eq!(PunishmentType::Unmute.undo(), None);
    assert_eq!(PunishmentType::Unban.undo(), None);
}

#[test]
fn punishment_types_round_trip_through_strings() {
    use std::str::FromStr;
    for kind in [
        PunishmentType::Kick,
        PunishmentType::Warn,
        PunishmentType::Mute,
        PunishmentType::Ban,
        PunishmentType::Unban,
    ] {
        let text = kind.to_string();
        assert_eq!(PunishmentType::from_str(&text).unwrap(), kind);
    }
}
