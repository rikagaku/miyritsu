#!/bin/sh
#
# Fail when a commit carries a CommandCode co-author trailer, or when it was
# committed by a CommandCode agent e-mail.
#
#   sh scripts/hooks/scan-coauthor.sh                  # scan HEAD
#   sh scripts/hooks/scan-coauthor.sh origin/develop..HEAD   # scan a range
#   sh scripts/hooks/scan-coauthor.sh --all            # scan every local ref
#
# Anything git log accepts as a revision works, so CI scans only what the
# merge request introduces instead of failing on history that predates it.
#
# The e-mail is checked rather than the display name: the user's own name may
# legitimately contain "Commandcode", while an agent commits as something like
# "CommandCodeBot <noreply@commandcode.ai>".

set -eu

if [ "$#" -eq 0 ]; then
    set -- HEAD
elif [ "$#" -eq 1 ] && [ "$1" = "--all" ]; then
    set -- --branches --tags
fi

status=0

echo "== commits with a CommandCode co-author trailer =="
trailer_hits=$(git log "$@" --format='%H %s' -i --grep='co-authored-by:.*command[ -]\?code' || true)
if [ -n "$trailer_hits" ]; then
    echo "$trailer_hits"
    status=1
else
    echo "none"
fi

echo
echo "== commits committed by a CommandCode agent e-mail =="
identity_hits=$(git log "$@" --format='%H %cn <%ce> %s' \
    | grep -iE '<[^>]*@[^>]*command-?code[^>]*>' || true)
if [ -n "$identity_hits" ]; then
    echo "$identity_hits"
    status=1
else
    echo "none"
fi

if [ "$status" -ne 0 ]; then
    echo
    echo "FAILED: history carries a CommandCode author." >&2
    echo "Strip the trailers with: git filter-branch -f --msg-filter scripts/hooks/strip-coauthor.sh --tag-name-filter cat -- --all" >&2
    exit 1
fi

echo
echo "OK: no CommandCode author in the scanned commits"
