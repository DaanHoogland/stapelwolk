# 0004: A separate tool migrates between database engines

## Context

Switch-back to Java CloudStack ([ADR 0002](0002-switch-back-guarantee.md)) needs MySQL or
MariaDB, because Java CloudStack runs only on those. Stapelwolk aims to support other engines
as well, such as PostgreSQL ([ADR 0003](0003-data-access.md)). An installation on another
engine would otherwise lose switch-back, which the guarantee does not allow.

## Decision

A separate migration tool is provided that moves a Stapelwolk database from one supported
engine to another, in both directions. It is its own binary, not part of the server or of
`stapelwolk-ctl`.

- Into another engine: an operator migrates the MySQL database of a CloudStack installation
  to, for example, PostgreSQL, then runs Stapelwolk on it.
- Back to MySQL: the tool converts the database back, after which Java CloudStack can run on
  it. This is how the switch-back guarantee holds on every engine.

## Consequences

- The tool reuses `stapelwolk-db`: the schema translations per engine and the dialect
  interface from ADR 0003.
- It runs offline, with the management servers stopped.
- A round trip (MySQL to another engine and back) must give a database that is equal to the
  original, row for row. That round trip is part of the test suite for every supported engine.
- It converts at one schema version and does not upgrade. Upgrades remain the job of the
  upgrade scheme (open question 12).
- A new engine counts as supported only once the tool handles it in both directions.
