#!/bin/sh
#
# Install the repository's git hooks into .git/hooks.
#
# Idempotent: re-running replaces the installed copies. Set
# core.hooksPath instead if you prefer a single shared directory.
set -eu

root=$(git rev-parse --show-toplevel)
src="$root/scripts/hooks"
dst="$root/.git/hooks"

for hook in commit-msg; do
    cp "$src/$hook" "$dst/$hook"
    chmod +x "$dst/$hook"
    echo "installed $dst/$hook"
done
