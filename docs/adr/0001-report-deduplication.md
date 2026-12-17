# ADR 0001: Reports are deduplicated per reporter

## Status

Accepted (2026-12-17)

## Context

Issues #87 and #94. Reported-message tracking lives in the `reported_messages` table. The
first design (#87) keyed it by `(guild, preset, message)`, which let exactly one person report
a message: the first click claimed it for everyone. The v1 behavior — and the expected one —
is that many people can report the same message, each one once, with a counter on the log
embed.

## Decision

1. The primary key widens to `(guild_id, preset_name, message_id, reporter_id)`. A claim is
   per reporter: the same person claiming again is a no-op, different people claim freely.
2. Legacy rows from the message-keyed shape are backfilled under the placeholder reporter
   `'0'`. The history predates per-reporter tracking, so the exact reporter is unknowable;
   the placeholder keeps the counter's magnitude instead of losing it.
3. `report_logs` stores the log embed reference per `(guild, preset, message)`. The first
   report posts the embed; every further reporter edits it in place, incrementing the
   counter. Deleting a preset clears both tables.
4. After a successful report the bot removes the reporter's own reaction (the bot's reaction
   stays as the button). A failed delivery frees that reporter's claim only
   (`unmark_own_report`); the staff revert (`/autoreport revert`) clears every claim of the
   message.

## Consequences

- The event router no longer holds per-message state beyond the claims table.
- The placeholder reporter `'0'` appears in old data; `reporter_count` counts rows, so the
  counter is accurate without special-casing it.
- `RULE-REPORT-CLAIM` in `AGENTS.md` documents the per-reporter rule.
