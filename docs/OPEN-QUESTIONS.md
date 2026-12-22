# Open questions

Decisions still to make. When one is settled, move it to an ADR under `docs/adr/`.

1. **Target version.** *Decided*, see [ADR 0001](adr/0001-cloudstack-baseline.md): follow
   `main` until 24.0.0 is tagged, start at 24.0.0, and stay compatible with later releases
   through a Stapelwolk upgrade scheme.
2. **Schema ownership after parity.** *Decided for now*, see
   [ADR 0002](adr/0002-switch-back-guarantee.md): the switch-back guarantee is maintained,
   so Stapelwolk stays on the CloudStack schema.
3. **DB access.** *Decided*, see [ADR 0003](adr/0003-data-access.md): `sqlx` with
   `sea-query`, engine agnostic by design, MySQL 8 and MariaDB as reference engines.
4. **Generated vs hand-written API types.** *Decided*, see
   [ADR 0005](adr/0005-generated-api-types.md): parameter and response types, dispatch and
   `listApis` are generated from `spec/api` at build time; behaviour is hand-written.
5. **Out-of-process contract.** gRPC (`tonic`) or JSON-RPC over Unix sockets? gRPC gives
   typed contracts in many languages. JSON-RPC is easier to debug and closer to the
   script tier.
6. **WASM tier.** Worth it for policy hooks, or is out-of-process enough?
7. **Mixed clusters.** Commit to a Java/Stapelwolk mixed cluster (needs the peer protocol and
   shared job semantics), or only support a stop-and-switch migration?
8. **Async job result blobs.** `job_result` holds serialized Java response objects. Can the UI
   and clients cope if Stapelwolk writes a normalised form, or does it have to imitate the
   Java one byte for byte?
9. **Licence and home.** *Decided*, see [ADR 0007](adr/0007-licence-and-trademarks.md):
   independent Apache-2.0 project with a move to the ASF kept open, `stapelwolk-*` packages,
   CloudStack named only as a factual reference, DCO sign-off and a licence check in CI.
10. **Crate naming.** *Decided*, see [ADR 0006](adr/0006-naming.md): `stapelwolk-` on every
    package, one word per element, drivers as `stapelwolk-<kind>-<name>`.
11. **24.0.x patch releases.** CloudStack will likely ship 24.0.1 and later patch releases.
    Accept installations on those as a migration source too, or require exactly 24.0.0?
12. **Upgrade mechanism.** Stapelwolk upgrades the database from one CloudStack release's
    schema to the next without CloudStack's upgrade code (ADR 0001). How: hand-written
    migrations (for example `sqlx` migrations), migrations generated from the difference
    between two schema specs, or a mix? Where is the version recorded: CloudStack's
    `version` table, a Stapelwolk table, or both? And how is each upgrade checked against
    the result of CloudStack's own upgrade? The mechanism has to work for every supported
    database engine (ADR 0003).
13. **Switch-back from other engines.** *Decided*, see
    [ADR 0004](adr/0004-engine-migration-tool.md): a separate migration tool converts between
    engines in both directions.
