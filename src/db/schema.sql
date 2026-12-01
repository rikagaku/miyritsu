-- miyritsu relational schema (SQLite)
--
-- SQLite is the current backend. Keep everything portable to Postgres:
-- no SQLite-only types in the domain, integer milliseconds for time.

CREATE TABLE IF NOT EXISTS guilds (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    log_channel_id  TEXT -- nullable: guilds without a log channel
);

CREATE TABLE IF NOT EXISTS users (
    id            TEXT PRIMARY KEY,
    is_moderator  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS command_permissions (
    guild_id     TEXT NOT NULL,
    command_name TEXT NOT NULL,
    allowed      TEXT NOT NULL DEFAULT 'private', -- 'public' | 'private' | JSON array of role ids
    min_viewer   TEXT NOT NULL DEFAULT 'private',
    PRIMARY KEY (guild_id, command_name),
    FOREIGN KEY (guild_id) REFERENCES guilds(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS punishments (
    case_number  INTEGER NOT NULL,
    guild_id     TEXT NOT NULL,
    user_id      TEXT NOT NULL,
    moderator_id TEXT NOT NULL,
    kind         TEXT NOT NULL,
    reason       TEXT NOT NULL,
    created_at   INTEGER NOT NULL, -- unix millis
    expires_at   INTEGER NOT NULL, -- unix millis
    undone       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (guild_id, case_number),
    FOREIGN KEY (guild_id) REFERENCES guilds(id) ON DELETE CASCADE
);

-- Case history: a user/moderator/guild may have many punishments.
CREATE INDEX IF NOT EXISTS idx_punishments_user    ON punishments (user_id);
CREATE INDEX IF NOT EXISTS idx_punishments_mod     ON punishments (moderator_id);
CREATE INDEX IF NOT EXISTS idx_punishments_guild   ON punishments (guild_id);

-- Instance of a case's log message, so it can be edited in place (#26).
-- A case has at most one log message per guild.
CREATE TABLE IF NOT EXISTS case_messages (
    guild_id    TEXT NOT NULL,
    case_number INTEGER NOT NULL,
    channel_id  TEXT NOT NULL,
    message_id  TEXT NOT NULL,
    PRIMARY KEY (guild_id, case_number),
    FOREIGN KEY (guild_id) REFERENCES guilds(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS auto_report_presets (
    id                 TEXT PRIMARY KEY,
    guild_id           TEXT NOT NULL,
    name               TEXT NOT NULL,
    kind               TEXT NOT NULL DEFAULT 'report', -- 'report' | 'emote'
    chat_id            TEXT NOT NULL,
    log_chat_id        TEXT NOT NULL,
    emoji              TEXT NOT NULL,
    emoji_id           TEXT,
    custom_emoji       INTEGER NOT NULL DEFAULT 0,
    react_new_messages INTEGER NOT NULL DEFAULT 1,
    already_reported   TEXT NOT NULL DEFAULT '[]', -- JSON array of message ids
    UNIQUE (guild_id, name), -- preset names are unique per guild, not globally
    FOREIGN KEY (guild_id) REFERENCES guilds(id) ON DELETE CASCADE
);

-- User feedback about the bot (#55). Kept for reference and review.
CREATE TABLE IF NOT EXISTS feedback (
    id          TEXT PRIMARY KEY,
    guild_id    TEXT,               -- null for feedback sent from DMs
    author_id   TEXT NOT NULL,
    message     TEXT NOT NULL,
    created_at  INTEGER NOT NULL    -- unix millis
);

CREATE INDEX IF NOT EXISTS idx_feedback_guild ON feedback (guild_id);
