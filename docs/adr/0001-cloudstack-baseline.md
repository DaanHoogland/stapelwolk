# 0001: Start at CloudStack 24.0.0, upgrade with a Stapelwolk scheme

## Context

Stapelwolk is a drop-in replacement for the CloudStack management server, so it needs a
fixed set of CloudStack contracts to match: API, schema, agent protocol and settings. Older
releases were already ruled out, and compatibility starts at 24.0. What remained open was
how to track CloudStack before 24.0.0 is tagged, and how to follow CloudStack releases
afterwards.

CloudStack moves its database from one release to the next with its own upgrade path: Java
`DbUpgrade` classes and the SQL scripts they run, recorded in the `version` table. Running
that path means running, or porting line by line, CloudStack's Java upgrade code.

## Decision

- **Until 24.0.0 is tagged**, the specs follow CloudStack's `main` branch. They are filed
  under `24.0.0` with `origin.snapshot: true`, and are refreshed from `main` as it moves.
- **When 24.0.0 is tagged**, all specs are regenerated from the tag. 24.0.0 is the first
  release Stapelwolk is compatible with.
- **After 24.0.0**, Stapelwolk stays compatible with later CloudStack releases. It does not
  reuse CloudStack's upgrade code or SQL scripts. Instead it has its own upgrade scheme that
  takes the database from one CloudStack release's schema to the next, and the result must
  be compatible with what CloudStack's own upgrade produces. The mechanism is not decided
  yet (open question 12).

## Consequences

- `spec/` gets a directory for each supported CloudStack release, starting with 24.0.0.
  A new release means extracting a new spec and writing the Stapelwolk upgrade to it.
- The migration path into Stapelwolk starts at CloudStack 24.0.0 or a later supported
  release.
- The upgrade scheme needs a way to prove compatibility: the schema after a Stapelwolk
  upgrade is compared with the release's `spec/schema/<version>.sql`, and the data with the
  result of CloudStack's own upgrade on the same starting database.
- How Stapelwolk records the schema version (CloudStack's `version` table, a table of its
  own, or both) is part of the upgrade mechanism decision.
