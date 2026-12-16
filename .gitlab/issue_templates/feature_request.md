<!--
Title: state the practical problem in plain words. No `feat:` prefix, no file or function names.
"Users are logged out after an hour" is a title; `fix(auth): token rotation` is not.

Write the body in two layers: a plain-language half that someone who does not read code can follow,
then technical detail. A missing answer is a decision, so record it as an open question instead of
leaving it implicit.
-->

## What happens today

<!-- Current behaviour, who is affected and how. Describe what exists, not what should exist. -->

## What must happen instead

1. MUST ...
2. MUST NOT ...

## Acceptance criteria

<!-- Numbered Given/When/Then, each mapped to a rule, including failure and boundary cases.
     Describe behaviour, never the implementation. -->

1. Given ..., when ..., then ... (RULE-<id>)
2. Given an invalid ..., when ..., then it is rejected with <code>

## How it will be verified

<!-- Tests per layer, plus a manual path from a clean start, including one case the system must refuse. -->

## Blast radius

<!-- One file, one package, or cross-cutting. -->

## Contract delta

<!-- Endpoints, payloads, status codes, error codes, formats. Say `none` when nothing changes. -->

## Data delta

<!-- Tables, columns, indexes, constraints, backfill, retention. Say `none` when nothing changes. -->

## UI delta

<!-- Components, states, keyboard and focus, tokens, and copy keys in both locales. Say `none` when nothing changes. -->

## Out of scope and non-goals

<!-- What must not change. This is binding, not advisory. -->

## Open questions

<!-- Each with a recommendation and a default, or `none`. Nothing blocking. -->

## Definition of ready

- [ ] Every acceptance criterion describes observable behaviour, not implementation
- [ ] Unaffected layers are marked as unchanged
- [ ] There is no blocking open question
