# Shared git hooks

A default hook standard for every project: point `core.hooksPath` at this
directory once and every repository on the machine runs it.

## Why this shape

Git only runs hooks from one directory, so a naïve "install a hook" copies
files and silently overwrites whatever the project already had. This standard
never copies into a project and never overwrites. Each hook is a thin wrapper
around `lib/dispatch.sh`, which runs, in order:

1. `<git-dir>/hooks/<name>` — a legacy hook already in the clone;
2. `<repo>/<hooks.projectDir>/<name>` — hooks committed with the project
   (`.githooks` by default);
3. `checks/<name>.d/*` — the defaults shipped here, run in name order.

Every step runs even when an earlier one fails, so one commit reports every
problem. A failing step fails the hook, and a step's output is only shown when
it fails.

## Install (once per machine)

```sh
sh git-hooks/install.sh
```

It copies the standard to `~/.config/git/hooks`, creates `~/.githooks` for
per-machine project hooks, and sets `core.hooksPath`. If `~/.gitconfig` is
managed read-only, it prints the `[include]` line to add instead.

## Per project

Commit a `.githooks/` directory with whatever the project needs — the standard
runs those *in addition to* its own checks:

```
.githooks/
  pre-commit      # project-specific checks
  commit-msg
```

Point somewhere else with `git config hooks.projectDir <dir>`.

## Checks shipped here

| Check | Rule |
| --- | --- |
| `checks/commit-msg.d/10-no-ai-coauthor` | Reject an AI-assistant co-author trailer (CommandCode and friends). Commits are authored only under the maintainer's own e-mail. |

## Adding a default check

Drop an executable into `checks/<hook>.d/` with a numeric prefix:

```
checks/pre-push.d/20-no-wip-commits
```

It receives the same arguments as the hook itself.

## Verifying history

The identity rule also has a history scan, which CI runs on the commits a
change introduces:

```sh
sh git-hooks/checks/commit-msg.d/10-no-ai-coauthor --scan origin/develop..HEAD
sh git-hooks/checks/commit-msg.d/10-no-ai-coauthor --scan --all
```

## Cleaning existing trailers

```sh
git bundle create /tmp/pre-rewrite.bundle --all      # back up first
git filter-branch -f --msg-filter git-hooks/strip-coauthor.sh \
    --tag-name-filter cat -- --all
```
