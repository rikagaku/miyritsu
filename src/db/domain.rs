//! Pure domain types. These have no knowledge of the database backend,
//! so switching SQLite -> Postgres never touches business logic.

use chrono::{DateTime, Utc};
use strum_macros::{Display, EnumString};

/// A moderation punishment kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, EnumString)]
#[strum(serialize_all = "lowercase")]
pub enum PunishmentType {
    Kick,
    Warn,
    Mute,
    Ban,
    Unkick,
    Unwarn,
    Unmute,
    Unban,
}

impl PunishmentType {
    /// The inverse punishment, or `None` if this is already an undo of
    /// another case (an undo of an undo makes no sense).
    pub fn undo(self) -> Option<Self> {
        match self {
            Self::Kick => Some(Self::Unkick),
            Self::Warn => Some(Self::Unwarn),
            Self::Mute => Some(Self::Unmute),
            Self::Ban => Some(Self::Unban),
            _ => None,
        }
    }
}

/// A single moderation case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Punishment {
    pub case: i64,
    pub guild_id: String,
    pub user_id: String,
    pub moderator_id: String,
    pub kind: PunishmentType,
    pub reason: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub undone: bool,
}

/// New case to persist. The case number is assigned by the repository.
#[derive(Debug, Clone)]
pub struct NewPunishment {
    pub guild_id: String,
    pub user_id: String,
    pub moderator_id: String,
    pub kind: PunishmentType,
    pub reason: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Where a case's log message lives, so it can be edited in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseMessage {
    pub guild_id: String,
    pub case: i64,
    pub channel_id: String,
    pub message_id: String,
}

/// A piece of user feedback about the bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    pub id: String,
    /// `None` when the feedback came from a DM.
    pub guild_id: Option<String>,
    pub author_id: String,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

/// New feedback to persist.
#[derive(Debug, Clone)]
pub struct NewFeedback {
    pub guild_id: Option<String>,
    pub author_id: String,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

/// Who can use a command in a given guild.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandPermission {
    pub guild_id: String,
    pub command_name: String,
    /// `public`, `private`, or a comma-separated list of role ids.
    pub allowed: String,
    pub min_viewer: String,
}

/// A guild registered in the bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    pub id: String,
    pub name: String,
    /// Channel where log events are published, when configured.
    pub log_channel_id: Option<String>,
    /// The community's pearl channel, when configured (#76).
    pub pearl_channel_id: Option<String>,
}

/// A Discord user known to the bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub is_moderator: bool,
}

/// What a preset does when it matches a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Display, EnumString)]
#[strum(serialize_all = "lowercase")]
pub enum PresetKind {
    /// React to new messages so users can report them.
    #[default]
    Report,
    /// Only react to new messages (autoemote).
    Emote,
}

/// An autoreport/autoemote preset, scoped to a guild.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoReportPreset {
    pub id: String,
    pub guild_id: String,
    pub name: String,
    pub kind: PresetKind,
    pub chat_id: String,
    pub log_chat_id: String,
    pub emoji: String,
    pub emoji_id: Option<String>,
    pub custom_emoji: bool,
    pub react_new_messages: bool,
    pub already_reported: Vec<String>,
}

/// Lifecycle of a forum thread the bot tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Display, EnumString)]
#[strum(serialize_all = "lowercase")]
pub enum ThreadState {
    /// Open and accepting messages.
    #[default]
    Open,
    /// Closed for new messages but still visible.
    Locked,
    /// Moved to the archive.
    Archived,
}

/// A forum thread tracked by the bot (#50).
///
/// The Discord thread itself lives on Discord; this record is the local
/// index that lets the bot find, update and archive it again later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRecord {
    pub id: String,
    pub guild_id: String,
    /// Forum channel the thread belongs to.
    pub channel_id: String,
    /// The thread's own channel id on Discord.
    pub thread_id: String,
    pub name: String,
    /// Opening message of the thread (the forum "post").
    pub starter_message_id: Option<String>,
    pub owner_id: String,
    pub state: ThreadState,
    /// Free-form tags stored as a JSON array of strings.
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
}

/// New thread to persist. The id is assigned by the repository.
#[derive(Debug, Clone)]
pub struct NewThread {
    pub guild_id: String,
    pub channel_id: String,
    pub thread_id: String,
    pub name: String,
    pub starter_message_id: Option<String>,
    pub owner_id: String,
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
}

/// Fields of a thread that may be changed after creation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadEdit {
    pub name: Option<String>,
    pub state: Option<ThreadState>,
    pub tags: Option<Vec<String>>,
}

/// A topcase: the moderation history of one topic, published in a forum
/// thread (#47).
///
/// The thread is the visible artifact; the cases are the punishments that
/// belong to the topic, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topcase {
    pub thread: ThreadRecord,
    pub cases: Vec<Punishment>,
}
