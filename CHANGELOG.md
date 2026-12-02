# Changelog

All notable changes to Miyritsu are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **Forum thread index** (`#50`): a repository, a SQLite adapter and a
  handler for tracking forum threads (create, find, list, rename, lock,
  archive, delete) with validated names and tags.
- **Topcases** (`#47`): one forum thread per moderation topic. Cases are
  linked to topics, and the thread renders the topic's history on demand.
  Commands: `/topcase open|view|assign|rename|archive|lock|list`.
- **Pearl** (`#5`): `/pearl <channel>` resurfaces a random old meme from the
  community's pearl channel, showing its text, author and a jump link.
- **Tickets and suggestions** (`#27`): `/ticket` opens a private staff ticket
  (one open per member); `/suggest` posts a suggestion and adds the vote
  reactions, and `/suggest tally` reports the score of a suggestion.

## [2.1.0] - 2026-12-01

Quality-of-life release for moderation: a per-guild event log, three new
commands, case messages that stay in sync, and a verification ladder that
proves the test suite actually asserts.

### Added

- **Case log** (`#20`): moderation events are published as embeds to a
  per-guild log channel, configured with `/config log-channel`. The channel
  is stored per guild and migrated automatically on existing databases.
- **`/clear`** (`#25`): delete recent messages from a user, splitting the
  selection into a bulk batch and individual deletes to respect Discord's
  two-week and single-message rules.
- **`/autoreport report`** (`#15`): report a specific message by id or link,
  routed through the preset watching that channel.
- **`/feedback`** (`#55`): send feedback to the developers from a server or
  a DM. Stored for review and forwarded to the developer when configured.
- **Verification ladder** (`#70`): `mido` runs syntax, size, analysis,
  tests, coverage and mutation gates, locally and in CI.

### Changed

- **Case messages stay in sync** (`#26`): a case's log message is tracked
  and edited in place when its reason changes or it is revoked, instead of
  posting a duplicate.
- **Report revoke** (`#36`): a reported message can be reverted so it can be
  reported again.
- User-facing text lives in `locales/` again; no embed string is hardcoded.

### Fixed

- **Locale interpolation**: rust-i18n substitutes `%{name}`, but every
  placeholder used `{name}`, so values were emitted verbatim
  (`Case #{case}`). All placeholders now use the percent form.
- **CI storage**: stopped caching `target/` (multi-GB, never reused per
  lockfile change); only the cargo registry is cached, written once per
  pipeline by a `.pre` job.

### Tooling

- Line coverage floor 50% (measured 52.1%), mutation kill rate 90%
  (measured 100% on the change).

## [2.0.0] - 2026-11-30

Rust rewrite. The legacy TypeScript codebase was removed and every command
was ported to Serenity 0.12 + Poise 0.6, backed by SQLx + SQLite behind
repository traits.

## [1.0.0]

Initial public release.
