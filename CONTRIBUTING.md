# Contributing to Miyritsu

Thanks for taking the time to contribute! This guide covers how to get the
project running, the conventions we follow, and what we expect from a merge
request.

By participating you agree to our [Code of Conduct](CODE_OF_CONDUCT.md).

## Prerequisites

- Rust (stable, **>= 1.94** — `sqlx 0.9` requires it)
- `pkg-config`, OpenSSL headers, and SQLite headers
  (`libssl-dev` and `libsqlite3-dev` on Debian/Ubuntu)
- Optional: Docker for the container workflow

## Getting started

```bash
git clone <repository-url>
cd miyritsu

cp .env.example .env   # fill in TOKEN, CLIENT_ID and the optional values
cargo build
cargo test
```

Environment variables:

| Variable           | Required | Description                                   |
| ------------------ | -------- | --------------------------------------------- |
| `TOKEN`            | yes      | Discord bot token                             |
| `CLIENT_ID`        | yes      | Application id                                |
| `GUILD_ID`         | no       | Registers commands in this guild (dev)        |
| `DEVELOPER_ID`     | no       | Receives error reports via DM                 |
| `DATABASE_URL`     | no       | Defaults to `sqlite://miyritsu.db`            |
| `PERMISSIONS_FILE` | no       | Defaults to `permissions.json`                |

## Project layout

```
src/
  commands/     slash commands, grouped by area (moderation, conf, util)
  db/           domain types, repository traits, SQLite adapter, schema
  handlers/     cross-cutting behavior: errors, logging, permissions,
                events, presets, reports, punishment service, threads,
                topcases, tickets and suggestions
  utils/        small helpers (duration parsing, filters, matches)
  tests/        integration tests
locales/        translations (en-US, pt-BR)
```

### Forum features (#50, #47, #27)

Three features build on the same idea: a Discord **forum thread** is the
visible artifact, and the bot keeps a local index of it.

- `handlers/thread.rs` — the base layer: validate names and tags, index a
  thread, and rename, lock or archive it. Everything else builds on it.
- `handlers/topcase.rs` — a topcase is one thread per moderation topic,
  tagged with a topic slug. Cases are linked to topics in `case_topics`,
  so the thread can render the topic's history on demand.
- `handlers/request.rs` — tickets and suggestions. A ticket is a private
  thread (one open per member); a suggestion is a public thread whose
  reactions are tallied into a score.

When adding a forum feature, depend on `ThreadRepository`/`ThreadHandler`
rather than talking to the Discord thread API directly: the index is what
makes a thread findable again on the next interaction.

Two `schema.sql` rules matter here: the loader splits the file on statement
terminators, so a comment can never be a standalone statement and can never
contain a terminator — keep it inside a statement or as the leading comment.

The important rule: **handlers and commands depend on the repository traits in
`src/db/repository.rs`, never on SQL directly.** All queries live in
`src/db/sqlite.rs`. That is what keeps another database backend swappable.

### Adding a database backend

The persistence layer is split so a new backend does not touch business logic:

1. `src/db/domain.rs` — pure types, backend-agnostic.
2. `src/db/repository.rs` — traits every backend implements.
3. `src/db/sqlite.rs` — the only place that writes SQL.

To add (for example) Postgres:

1. Create `src/db/postgres.rs` with a connection type and one struct per
   repository trait.
2. Implement each trait, mapping driver errors into `BotErr`.
3. Add `build_postgres_repositories(...) -> Repositories` in `src/db/mod.rs`.
4. Select the backend at startup based on configuration.

If a command or handler needs changes, the abstraction leaked — fix it there
instead.

## Before opening a merge request

Run the same checks CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

Everything must pass. `clippy` is treated as an error gate, not a suggestion.

### The verification ladder (mido)

Beyond fmt/clippy/test, the repo runs [`mido`](https://github.com/alessandromalacarne/mido)
— a six-gate ladder (syntax → size → analysis → tests → coverage → mutation)
configured in `.mido.toml`. The mutation gate is what proves the tests actually
assert: mutants that survive mean the tests miss real regressions.

Install the tools once (they also ship in a `nix develop` shell):

```bash
cargo install --locked cargo-llvm-cov cargo-mutants tokei rust-code-analysis-cli
rustup component add llvm-tools-preview
curl -fsSL https://raw.githubusercontent.com/alessandromalacarne/mido/v0.5.0/install.sh | sh
```

Then run the ladder before pushing:

```bash
mido                       # the whole ladder, change-scoped mutation
mido --gate size           # one gate
mido --json                # machine-readable verdict
```

Exit codes: `0` ship-ready, `1` a gate failed, `2` a gate could not run
(`INCOMPLETE`, e.g. a missing tool — never a pass). The floors in `.mido.toml`
were measured on this repo; raise them as coverage improves, never lower them
to get a green run.

## Branching and merge requests

- Branch from `develop`, never from `master`.
- Name branches `feature/<issue>-<short-description>` (or `fix/`, `docs/`).
- Target `develop` with your merge request.
- Keep merge requests focused: one issue per merge request when possible.
- Reference the issue in the description (`Resolves #123`).

`master` is protected: it only accepts merges from maintainers.

## Commit messages

We use [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <short summary>

<optional body explaining why>

Resolves #123
```

Common types: `feat`, `fix`, `refactor`, `docs`, `build`, `chore`, `test`, `ci`.

- Write the summary in the imperative mood ("add", not "added").
- **Never add an AI-assistant co-author trailer.** No `Co-authored-by:
  CommandCodeBot`, or any other agent identity: commits are authored only
  under the maintainer's own e-mail. See [Shared git hooks](#shared-git-hooks)
  for the local hook and the CI check that enforce it.
- Put the affected area in the scope when it helps: `feat(rust): ...`,
  `ci: ...`, `docs: ...`.
- Reference the issue in the body.

## Code conventions

- Prefer explicit error handling: return `BotErr` from fallible functions;
  never `unwrap()` on user input, filesystem, or network results.
- Always localize user-facing strings (`locales/*.yml`, en-US and pt-BR).
  Command descriptions must fit Discord's 100-character limit.
- Interpolation in locales is rust-i18n syntax: **`%{name}`**, not `{name}`.
  A plain `{name}` is emitted verbatim (the placeholder never gets replaced),
  which is why every placeholder in `locales/` uses the percent form.
- Document public items with `///` doc comments — `cargo doc` must stay clean.
- Add tests for behavior you introduce; unit tests live next to the code,
  integration tests in `src/tests/`.

## Shared git hooks

The repository carries a hook standard in `git-hooks/` that is meant to be
pointed at once per machine and reused by every project:

```sh
sh git-hooks/install.sh
```

That installs the standard under `~/.config/git/hooks` and sets
`core.hooksPath` to it. Every hook is a wrapper around
`git-hooks/lib/dispatch.sh`, which runs, in order:

1. the clone's legacy hook in `.git/hooks/`;
2. the project's committed hooks in `.githooks/` (configurable with
   `hooks.projectDir`);
3. the defaults in `git-hooks/checks/<hook>.d/`.

Nothing is overwritten: a project keeps its own hooks and the standard adds
its checks on top. A failing step fails the hook, and every step still runs so
one commit reports every problem.

Only one rule ships today — `checks/commit-msg.d/10-no-ai-coauthor`:
**never add an AI-assistant co-author trailer**. Commits are authored only
under the maintainer's own e-mail. The same script scans history when CI asks:

```sh
sh git-hooks/checks/commit-msg.d/10-no-ai-coauthor --scan origin/develop..HEAD
```

The `commits` CI job runs exactly that on the commits a merge request
introduces.

### Cleaning trailers from history

```sh
git bundle create /tmp/pre-rewrite.bundle --all      # back up first
git filter-branch -f --msg-filter git-hooks/strip-coauthor.sh \
    --tag-name-filter cat -- --all
```

`master`, `develop` and release branches are protected on the server, so the
rewrite has to be pushed by someone allowed to force-push them.

## Reporting bugs and requesting features

Use the issue templates. For security problems, follow [SECURITY.md](SECURITY.md)
— do not open a public issue.
