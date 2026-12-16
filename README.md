<h1 align="center"> Miyritsu </h1>

<!-- Badges, about the repository itself -->
<p align="center">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL%20v3-blue.svg"></a>
</p>

Miyritsu is an extensible self-hosting bot that aims to create a simple and powerful moderation system to make staffers' life easier. From moderators to moderators.

## 📝 History
She was initially created as a private bot in a Discord community called [**Servidor da Fhany**](https://discord.com/invite/fhany), and now has the proposal to help other communities with the tools that we use.

## 🦀 Stack
Miyritsu is written in Rust:

- [Serenity](https://github.com/serenity-rs/serenity) for the Discord API
- [Poise](https://github.com/serenity-rs/poise) for slash commands
- [SQLx](https://github.com/launchbadge/sqlx) with SQLite, behind repository traits so another backend (e.g. Postgres) can be plugged in later
- [rust-i18n](https://github.com/longbridge/rust-i18n) for localization (en-US and pt-BR)

## ⚙️ Configuration
Create a `.env` file in the project root (see `.env.example`):

```env
TOKEN=your_bot_token
CLIENT_ID=your_application_id
GUILD_ID=your_development_guild_id    # optional: registers commands in this guild
DEVELOPER_ID=your_user_id             # optional: absolute bot control; also receives error reports via DM
DATABASE_URL=sqlite://miyritsu.db
PERMISSIONS_FILE=permissions.json
```

Per-command permissions for each guild live in `permissions.json`.

`DEVELOPER_ID` gives that user absolute control of the bot: every command
in every guild, bypassing `permissions.json` and Discord permission
requirements. A missing, invalid or ordinary id grants nothing.

Each command has two independent permission dimensions, both following
the same policy (`"public"`, `"private"` or a role-id list):

- `allowed` (**exec**): who may run the command.
- `minViewer` (**read**): who may see/consult the command.

## 🛠️ Development

```bash
cargo build                           # build
cargo test                            # unit + integration tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all
```

Or with containers:

```bash
./scripts/dev                              # dev container + shell
docker compose --profile prod up -d --build   # production
```

The production image is a multi-stage build (Rust builder → slim Debian
runtime), runs as a non-root user, and keeps SQLite on a named volume
(`miyritsu_data`). A healthcheck verifies the process is alive.

## ☁️ Discloud

Only the executable is delivered: the Discloud bundle contains
`discloud.config`, a minimal `Dockerfile` (from `docker/Dockerfile.discloud`),
the prebuilt `miyritsu` binary and `permissions.json`. No source code, `Cargo.*`
or `locales/` are uploaded. Discloud uses its Dockerfile flow (`MAIN=Dockerfile`)
to run the prebuilt binary; data persists in `/home/discloud`
(`DATABASE_URL` defaults to `sqlite:///home/discloud/miyritsu.db`). Set
`TOKEN`, `CLIENT_ID`, and optional variables in the dashboard; `.env` is never
uploaded.

```bash
# Build the binary and the flat .zip (default: target/discloud/miyritsu.zip)
./scripts/discloud-package

# Use an already built x86_64 Linux executable
./scripts/discloud-package --binary target/release/miyritsu

# Build, stage and upload only the executable bundle via discloud-cli
./scripts/discloud-deploy
./scripts/discloud-deploy commit <APP_ID>   # update an existing app

# Login once with the API token
discloud login
```

The package script builds the release binary with Docker using the existing
`Dockerfile` builder stage (`--binary`/`DISCLOUD_BINARY` skips the build). It
never uploads from the repository root; the staging directory is
`target/discloud/package`.

The Nix flake provides `discloud-cli` (Node.js >= 22) and a dev shell:

```bash
nix develop                         # discloud + python3
nix run .#discloud-cli -- --version
```

Without Nix for the CLI, install it with `npm install -g discloud-cli`.

## 🐛 Debugging
The dev image ships `gdb` and `lldb`. To attach a debugger:

```bash
./scripts/debug        # builds a debug binary and starts lldb-server on :2129
```

Then attach with the VS Code `lldb` launch configuration (`.vscode/launch.json`).

## 🛠️ Documentation
All extra documentation and guides are organized in our wiki. Access it from the repository's wiki tab.

## 🤝 Contributing
See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, conventions and the checks
CI runs. By participating in this project you agree to abide by the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Support
Rikagaku has a Discord server, [click here](https://discord.gg/XqAakRawbA)!
