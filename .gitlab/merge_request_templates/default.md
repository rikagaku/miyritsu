<!--
Title: state the problem this solves in plain words, as a user would describe it.
No `feat:`/`fix:` prefix, no file or function names. See the standard, section 5.8.
-->

## Summary

<What changed and why, in two or three sentences. State the problem, not the diff.>

Closes #<n>

## Type of change

- [ ] Feature
- [ ] Bug fix
- [ ] Refactor (behaviour unchanged)
- [ ] Docs
- [ ] Test
- [ ] CI / build
- [ ] Performance
- [ ] Chore

## How it was verified

Commands actually run, with their result. "Validated" is not evidence.

```shell
<check command>   # passes
<test command>    # <n> passed, 0 failed, 0 skipped
```

Tests added or changed:

- `<test name>` — <what it proves>

If a claim could not be measured, say so here and link the issue that tracks the measurement.

## Security impact

<What the change does to the attack surface. Write `none` only when that is true and you checked:
auth, authorization, input validation, secrets, logging, dependencies.>

## Data and migration impact

<Schema, backfill, retention or destructive operations, with the rollback or restore path. Write
`none` when nothing changes.>

## Compatibility and contract impact

<Public API, schema, protocol or format changes, and whether they are additive or breaking. Write
`none` when nothing changes.>

## UI changes

<Screenshots, before and after. Confirm keyboard reachability, focus visibility, contrast, and that
every new string exists in both locales. Write `none` when there is no UI change.>

## Documentation

- [ ] Documentation updated in this change
- [ ] Not needed, because <reason>

## Reviewer notes

<Anything the reviewer should be suspicious about, a decision worth questioning, or a deliberate
trade-off. Do not leave this as "nothing".>

---

## Checklist

- [ ] The issue exists and its acceptance criteria are met
- [ ] Commits are atomic and each one builds on its own
- [ ] No co-author trailer in any commit
- [ ] Check command passes (format, lint with warnings as errors, type check, build)
- [ ] Test command passes; new tests would fail without the change
- [ ] No secret, credential or personal data added
- [ ] No unrelated change, dead code or commented-out code in the diff
- [ ] Migrations tested from an empty database, rollback documented
- [ ] Behaviour change updates the matching doc or contract
- [ ] Performance budget not regressed, or the regression is measured and accepted
