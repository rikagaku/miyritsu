# Documentation

The single entry point for this project's documentation. If a decision is not written here, it is
not a decision yet.

Everything in this tree is written in English. User-facing product copy lives in the locale
catalogs, never here.

## Index

| Document | What it answers |
| --- | --- |
| [`architecture.md`](./architecture.md) | What the boundaries and data flow are |
| [`contracts/`](./contracts/) | Public interfaces, formats and error codes |
| [`adr/`](./adr/) | Why non-obvious choices were made |
| [`runbook.md`](./runbook.md) | How to start, stop, back up, restore and diagnose |
| [`CHANGELOG.md`](../CHANGELOG.md) | What changed for users, per release |

## Rules for this tree

- **Two homes.** Business rules and contracts live here. Implementation docs live next to the
  code. Never duplicate one into the other.
- **One canonical reference per topic.** Especially commands: a single exhaustive list with usage,
  aliases, subcommands, required permission, effect and examples. Other docs point to it.
- **Docs change with the behaviour.** A parser, schema or command that drifts from its
  documentation is a defect.
- **Document the why.** Invariants, side effects, file formats, magic numbers, failure modes and
  known limitations — not a line-by-line narration of the code.
- **Examples must be executable or validated.** A stale example is worse than no example.
- **Rules get stable ids** and are written so a test can assert them.
- **Diagrams are ASCII**, so they stay reviewable in a diff.

## Architecture

Describe the layers and the direction of dependencies. One line per boundary, and what crosses it.

```
<ASCII diagram: adapters -> core <- adapters>
```

Dependencies point inward. If two modules need each other, the shared concept belongs in the core.

## Known limitations

Deliberate approximations and accepted trade-offs, so they are not rediscovered as bugs.

- <limitation, and why it is accepted>
