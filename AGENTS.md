# AGENTS.md

Project-specific operating rules for **miyritsu**.

The portable engineering baseline is not copied into this repository. It lives once at
`~/.agents/STANDARD.md`, reachable through the `.agents` symlink at the root. Read it first; it
applies in full. This file adds only what is unique to this repository and may override the baseline
only on stack, commands, domain vocabulary, module layout and the name of the locale pair. It never
weakens a non-negotiable.

`.agents` is a symlink to `~/.agents`, ignored by git. Never copy the standard here; update the
global one once and every project follows.

When the two disagree, state the reason in a decision record instead of silently picking one.

---

## 1. What this project is

Miyritsu is an extensible self-hosted Discord moderation bot (AGPL v3): punishments with a case
history, a log channel, per-command permissions, autoreport/autoemote presets, forum-thread
features (topcases, tickets, suggestions), pearls and feedback. It serves Discord communities
("from moderators to moderators"); the web dashboard and any non-Discord surface are out of scope.

- **Status:** active
- **Owner:** Myna
- **Release model:** versioned releases (v2.2.0 in progress)

## 2. Stack

| Concern | Choice | Version |
| --- | --- | --- |
| Language | Rust (edition 2021) | 1.100 |
| Runtime | tokio | async runtime, pinned in Cargo.lock |
| Framework | serenity + poise (slash commands) | 0.12.4 / 0.6.1 |
| Database | SQLite via SQLx (behind repository traits) | sqlx 0.9 |
| Toolchain | cargo + clippy + rustfmt | stable |

Pin versions in the lockfile. The Nix flake (`flake.nix`) pins the toolchain for development.

## 3. Commands

One command per concern. CI runs exactly these.

| Concern | Command |
| --- | --- |
| Install | `cargo fetch` |
| Dev | `cargo run` (reads `.env`; `./scripts/dev` for the dev container) |
| Build | `cargo build` |
| Format | `cargo fmt --all` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Type check | included in the build/clippy pass |
| Check (format + lint + type) | `cargo fmt --all && cargo clippy --all-targets -- -D warnings` |
| Test (full suite) | `cargo test` |
| Test (single module) | `cargo test <name>` |
| Migrate | automatic: `db::sqlite::connect` applies `src/db/schema.sql` and idempotent migrations on boot |
| Seed | none |
| Release | `cargo build --release` (Discloud: `./scripts/discloud-package`) |

## 4. Layout

```
src/main.rs          wiring: startup, framework, authorization entry point
src/startup.rs       environment reading and gateway intents
src/commands/        poise commands; pure helpers + unit tests beside each command
src/handlers/        domain services and pure logic (punishments, presets, permissions, ...)
src/db/              schema, domain types, repository traits, SQLite adapters
src/utils/           shared helpers (duration parsing, emoji filters, matchs)
locales/             rust-i18n catalogs (command.yml, error.yml, log.yml)
checks/              hook checks; git-hooks/ ships the shared hook standard
```

Rules that are specific to this layout: handlers depend only on repository traits, never on SQL
(`src/db/sqlite/` is the only module that knows SQL). Pure logic lives beside its command/handler
and is unit tested without a gateway.

## 4.1 Branches

Git flow. Concrete names as used on the remote.

| Branch | Name | Notes |
| --- | --- | --- |
| Production | `master` | the owner merges; the agent never does |
| Integration | `develop` | the agent pushes and merges MRs here |
| Feature | `fix/<issue>-<slug>`, `feat/<issue>-<slug>` | from integration, into integration |
| Release | `release/v2.2.0` | exists; the owner owns the release boundary |

## 5. Domain vocabulary

| Term | Meaning | Canonical type |
| --- | --- | --- |
| Case | one moderation punishment record, numbered per guild | `Punishment` |
| Topcase | one forum thread grouping a topic's cases | `Topcase` |
| Preset | one autoreport or autoemote configuration | `AutoReportPreset` |
| Report | one reported message under a report preset | `reported_messages` row |
| Pearl | a resurfaced old meme from the pearl channel | `/pearl` command |
| Read/exec | per-command permission dimensions (see vs run) | `CommandRoles` |

## 6. Business rules

- **`RULE-CASE-NUMBER`** — case numbers are sequential per guild, assigned atomically by the
  repository.
- **`RULE-REPORT-CLAIM`** — one message can be reported once **per person**: the first mark by a
  reporter claims it and their reaction is lifted; every further reporter increments the counter
  on the log embed (edited in place). (#94)
- **`RULE-KIND-SCOPE`** — a scoped preset handler only ever sees, creates, edits or removes its
  own kind.
- **`RULE-DEVELOPER`** — the `DEVELOPER_ID` user bypasses every authorization check; a missing or
  ordinary id grants nothing.
- **`RULE-LOCALES`** — every user-facing string exists in pt-BR and en-US; the catalogs define the
  same key set.
- **`RULE-NO-PANIC`** — no `.unwrap()` in production code (`unwrap_used = "deny"`); boot failures
  exit with a clean error.

## 7. Data

- **Authoritative store:** SQLite (`DATABASE_URL`, default `sqlite://miyritsu.db`).
- **Migrations:** idempotent, applied by `db::sqlite::connect` on boot; tested from an empty and
  from a legacy database (`src/tests/db.rs`).
- **Retention:** feedback and cases are kept indefinitely; removing a preset clears its report
  history.
- **Backups:** the SQLite file is the backup unit (Discloud persists the app root).

## 8. Configuration

Every key is documented in `.env.example`. Real values never enter the repository.

| Key | Purpose | Required | Default |
| --- | --- | --- | --- |
| `TOKEN` | Discord bot token | yes | none |
| `CLIENT_ID` | application id | yes | none |
| `GUILD_ID` | registers slash commands in this guild | no | none |
| `DEVELOPER_ID` | absolute bot control; also receives error reports | no | none |
| `DATABASE_URL` | SQLite location | no | `sqlite://miyritsu.db` |
| `PERMISSIONS_FILE` | per-guild command permissions file | no | `permissions.json` |
| `RUST_LOG` | log level | no | `info` |

## 9. Locales

- Default locale: `pt-BR`.
- Secondary locale: `en` (en-US strings).
- Both ship complete. Catalog location: `locales/` (`command.yml`, `error.yml`, `log.yml`).
- A key present in one catalog and missing from the other is a defect, enforced by the
  `both_locales_define_the_same_key_set` test.

## 10. Performance budgets

| Budget | Target | Measurement |
| --- | --- | --- |
| Preset load on the message hot path | no report-array parsing (report rows live in their own table) | `cargo test` (`reporting_a_message_is_an_atomic_claim`) |

## 11. Design system

- Tokens: none (Discord embeds; colors are named constants in `handlers/event_log.rs`).
- Component library: none.
- Reference design: none.

## 12. Local environment

```shell
cp .env.example .env   # fill TOKEN, CLIENT_ID
cargo run              # registers commands in GUILD_ID when set
```

Demo credentials: none. Never put a real token in the repository.

## 13. Distribution and license

- **Distribution model:** public package (Discloud bundle + Docker image).
- **License:** AGPL v3.
- **Dependency license policy:** keep licenses in Cargo.lock as published; a new copyleft runtime
  dependency needs a decision record.

## 14. Known limitations

- Discord gateway-dependent flows (kick, thread creation, DM dialogs) are not unit-testable with
  serenity's concrete `Http`; they are covered by inspection and manual verification.
- The moderation timeout cap follows Discord's 28-day limit; `1m` in a duration means one month.
- Report history is per (guild, preset name): deleting a preset deletes its report history.
