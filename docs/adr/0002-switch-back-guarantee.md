# 0002: Keep the switch-back guarantee

## Context

The compatibility contract promises that an operator can stop Stapelwolk and start Java
CloudStack on the same database again. Keeping that promise constrains every write
Stapelwolk makes. Open question 2 asked whether that promise holds for good, or whether
it is dropped at some point so that Stapelwolk can change the schema freely.

## Decision

For now the switch-back guarantee is maintained. At any time, the database Stapelwolk
leaves behind must work with the Java CloudStack release it targets.

This is revisited only through a new ADR that supersedes this one.

## Consequences

- Every row Stapelwolk writes must stay valid for Java CloudStack: encrypted values,
  password hashes, JSON blobs with Java class names, states, soft deletes and counts (see
  [COMPATIBILITY.md](../COMPATIBILITY.md#2-database)).
- No changes to CloudStack tables beyond what the targeted release's schema defines.
  Stapelwolk-only tables are allowed only if Java CloudStack keeps working with them
  present.
- Stapelwolk's upgrade scheme ([ADR 0001](0001-cloudstack-baseline.md)) must leave a
  database that Java CloudStack of the new release accepts as its own.
- Switch-back is part of the conformance suite: a scenario run on Stapelwolk is followed
  by a run of Java CloudStack on the same database.
