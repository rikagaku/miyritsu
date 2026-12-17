# Architecture decision records

Every non-obvious technical decision in this project lives here. A decision that exists only in a
merge request description, a commit message or a chat thread does not exist.

## When a record is required

Write one when a choice:

- changes a public contract, format, dependency, architecture or security posture;
- has more than one defensible option;
- will be expensive to reverse;
- needs to explain a trade-off to a future maintainer.

Trivial choices do not need a record. If it fits in one sentence and nobody will ask why, skip it.

## How to write one

1. Copy [`0000-template.md`](./0000-template.md).
2. Rename it to `NNNN-<slug>.md` with the next free number, zero-padded to four digits.
3. Fill in every section. An option list with one option is not a decision, it is an
   announcement.
4. Open the merge request that applies the decision. The record and the code land together.

## Rules

- **One decision per record.** If it needs "and", it is two records.
- **Immutable once accepted.** Never rewrite the body of an accepted record. To change direction,
  write a new record and mark the old one `Superseded by NNNN`.
- **Status is explicit:** `proposed`, `accepted`, `superseded` or `rejected`. Each has a date.
- **Open decisions are tracked in one place** and removed from that list once the record is
  accepted.
- **State the reversal boundary.** A decision with no condition under which it should be revisited
  cannot be evaluated later.

## Index

| Record | Title | Status |
| --- | --- | --- |
| [0000](./0000-template.md) | Template | n/a |

Add a row per record when it is accepted.
