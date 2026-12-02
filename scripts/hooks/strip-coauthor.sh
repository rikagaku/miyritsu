#!/bin/sh
#
# Strip CommandCode co-author trailers from every commit message.
#
# Rewrites history: back up first (git bundle create /tmp/pre.bundle --all),
# run it on a quiet branch, then push with --force. The message filter reads
# the message on stdin, which is what filter-branch passes to --msg-filter.
#
#   git filter-branch -f --msg-filter scripts/hooks/strip-coauthor.sh \
#       --tag-name-filter cat -- --all
#
LC_ALL=C sed -e '/^[Cc][Oo]-[Aa][Uu][Tt][Hh][Oo][Rr][Ee][Dd]-[Bb][Yy]:.*[Cc][Oo][Mm][Mm][Aa][Nn][Dd][Cc][Oo][Dd][Ee]/d' \
            -e '/^[Cc][Oo]-[Aa][Uu][Tt][Hh][Oo][Rr][Ee][Dd]-[Bb][Yy]:.*[Cc][Oo][Mm][Mm][Aa][Nn][Dd][-][Cc][Oo][Dd][Ee]/d'
