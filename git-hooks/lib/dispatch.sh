#!/bin/sh
#
# Shared hook dispatcher.
#
# Every hook in this directory is a two-line wrapper around this script. It
# runs, in order:
#
#   1. the project's existing hook in <git-dir>/hooks/<name>   (legacy)
#   2. the project's committed hook in <repo>/.githooks/<name> (shared)
#   3. every check in checks/<name>.d/*                        (defaults)
#
# So a project keeps its own hooks, this directory adds defaults on top, and
# pointing core.hooksPath here never silently disables anything.
#
# A failing step fails the hook; the remaining steps still run so one run
# reports every problem. Anything a step prints is only shown on failure.

set -u

hook=${GIT_HOOK_NAME:-$(basename "$0")}
# The dispatch lives in <shared>/lib, so the shared root is its parent.
shared=${GIT_HOOKS_SHARED:-"$(cd "$(dirname "$0")/.." && pwd)"}
status=0

# Resolve symlinks so a project hook cannot re-invoke this same file.
resolve() {
    readlink -f "$1" 2>/dev/null || printf '%s' "$1"
}

self=$(resolve "$shared/$hook")

# Run one hook file, reporting its output only when it fails.
run_hook() {
    path=$1
    shift

    [ -f "$path" ] || return 0
    [ -x "$path" ] || [ -x "$(resolve "$path")" ] || return 0
    [ "$(resolve "$path")" = "$self" ] && return 0

    if ! out=$("$path" "$@" 2>&1); then
        printf '%s\n' "$out" >&2
        status=1
    fi
    return 0
}

# 1. Legacy per-clone hooks.
git_dir=$(git rev-parse --absolute-git-dir 2>/dev/null) || git_dir=""
if [ -n "$git_dir" ]; then
    run_hook "$git_dir/hooks/$hook" "$@"
fi

# 2. Project hooks committed with the repository.
project_root=$(git rev-parse --show-toplevel 2>/dev/null) || project_root=""
project_dir=$(git config --get hooks.projectDir 2>/dev/null) || project_dir=""
project_dir=${project_dir:-.githooks}
if [ -n "$project_root" ] && [ -d "$project_root/$project_dir" ]; then
    run_hook "$project_root/$project_dir/$hook" "$@"
fi

# 3. Built-in default checks, run in name order.
checks="$shared/checks/$hook.d"
if [ -d "$checks" ]; then
    for check in $(ls "$checks" 2>/dev/null | sort); do
        run_hook "$checks/$check" "$@"
    done
fi

exit "$status"
