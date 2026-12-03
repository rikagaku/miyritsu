#!/bin/sh
#
# Install the shared hook standard for the current user.
#
#   sh ~/.config/git/hooks/install.sh            # or from any clone of the std
#   sh ~/.config/git/hooks/install.sh --project  # ...and a project .githooks dir
#
# What it does:
#
#   1. copies the standard into ~/.config/git/hooks (when run from elsewhere)
#   2. sets core.hooksPath globally, so every repository picks it up
#   3. creates ~/.githooks as the shared project-hook directory used by both
#      the standard and any repository that sets hooks.projectDir
#
# Idempotent: re-running updates the copies without touching project hooks.
set -eu

std_dir=$(cd "$(dirname "$0")" && pwd)
target="$HOME/.config/git/hooks"

if [ "$std_dir" != "$target" ]; then
    mkdir -p "$target"
    cp -R "$std_dir/." "$target/"
fi

chmod +x "$target/lib/dispatch.sh" "$target/"/checks/*/* 2>/dev/null || true
chmod +x "$target"/* 2>/dev/null || true

mkdir -p "$HOME/.githooks"

# A user's ~/.gitconfig may be read-only (managed by the machine), so the
# standard ships a fragment and asks to include it rather than editing it.
fragment="$target/gitconfig"
if git config --global core.hooksPath >/dev/null 2>&1; then
    git config --global core.hooksPath "$target" 2>/dev/null || {
        echo "note: could not write ~/.gitconfig; add this include manually:" >&2
        printf '  [include]\n      path = %s\n' "$fragment" >&2
    }
fi

echo "shared hooks:   $target"
echo "hooksPath:      $(git -c include.path="$fragment" config --get core.hooksPath || echo unset)"
echo "project hooks:  $HOME/.githooks"
echo
echo "If git does not pick the standard up, add to ~/.gitconfig:"
printf '  [include]\n      path = %s\n' "$fragment"
