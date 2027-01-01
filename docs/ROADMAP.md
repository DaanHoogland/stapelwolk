# Roadmap

Each phase ends at a [compatibility level](COMPATIBILITY.md#compatibility-levels) that a test
suite proves. The phases are ordered so that Stapelwolk can run next to a real CloudStack
early, and earn trust before it writes anything.

## Phase 0: Contracts

- [x] Workspace skeleton, dependency-rule check, licence headers.
- [x] `xtask spec-extract source`: API commands and responses, agent command catalogue and
  Gson adapters, read from the Java sources at a git revision (24.0.0 from `main`).
- [x] `xtask spec-extract db`: schema snapshot and setting catalogue from a deployed database.
- [x] Schema spec from a database freshly deployed from `main`.
- [x] Settings spec from that database after one management server start.
- [ ] Regenerate all specs from the 24.0.0 release tag once it exists.
- [x] CI: fmt, clippy, tests, `xtask check`, the minimum Rust version, a DCO sign-off check
  and `cargo-deny` ([ADR 0007](adr/0007-licence-and-trademarks.md)), and the schema spec
  loaded into MySQL 8.0 and 8.4 and MariaDB 10.11 and 11.4.
- [x] Sea-query identifiers generated from `spec/schema` at build time, and
  `xtask check-tables` for table ownership ([ADR 0003](adr/0003-data-access.md),
  [ADR 0005](adr/0005-generated-api-types.md)).
- [x] `stapelwolk-db`: a `sqlx` MySQL pool opened from `db.properties`, the schema-version
  gate, and `sea-query` statements run with their values bound. Tested against MySQL 8.0
  and 8.4 and MariaDB 10.11 and 11.4 in CI.
- [ ] Encrypted `db.cloud.password` (`ENC(...)`), with the key from `stapelwolk-crypto`.
- [x] `stapelwolk-config`: settings resolved as `ConfigKey.value()` and `valueInScope()` do,
  at global, account and domain scope, including the domain inheritance switches and the
  fallback through parent scopes; typed values parsed as Java parses them.
- [ ] Settings at zone, cluster, storage pool, image store and management server scope;
  encrypted (`Hidden`/`Secure`) values once `stapelwolk-crypto` decrypts them.
- [x] `stapelwolk-identity`, read side: accounts and domains by id and UUID (removed ones left
  out), account types and their role types, and the `Hierarchy` that settings resolve
  through. `RoleType` moved to `stapelwolk-core`.
- [x] Response object names in the API spec, extracted from `setObjectName(...)` calls and
  `super("...")` constructors ([ADR 0005](adr/0005-generated-api-types.md)).
- [ ] `spec/api/24.0.0/object-names.manual.json` filled in for the 75 command classes where the
  extracted names leave a choice made at run time, recorded from a running CloudStack with
  the conformance harness.
- [x] `stapelwolk-codegen`, run from `build.rs` of `stapelwolk-api`: response structs with
  their field metadata, and JSON writing as CloudStack's Gson setup does it, with snapshot
  tests ([ADR 0005](adr/0005-generated-api-types.md)).
- [x] `stapelwolk-codegen` for commands: a struct per command class with typed parameters,
  parsed as `ParamUnpackWorker` and `ParamProcessWorker` do (with their error texts), command
  metadata for dispatch and `listApis`, typed handlers in a registry, class selection by
  caller, and the JSON envelope of `ApiResponseSerializer`.
- [ ] The `listApis` response, XML writing, async job replies, and
  `cargo xtask codegen --out <dir>`.
- [x] Conformance harness on top of cloudstack-rs (v0.2.0, raw calls): JSON scenarios,
  recordings of a reference CloudStack, normalisation (UUIDs, dates) and a structural diff
  that includes key order.
- [x] An in-process Stapelwolk target for the harness (`compare --in-process`), with
  request handling as `ApiServer` does it, CloudStack's error envelope in JSON and XML, and
  `cserrorcode` in `CsError`. The `errors` scenario passes and is checked in CI.
- [x] XML for successful replies, as `ApiResponseSerializer` writes it. Checked by a rendering
  test: a `listCapabilities` handler that returns the recorded values matches the reference
  in JSON, XML and the server default.
- [x] The first real handler, `listCapabilities`: settings through `stapelwolk-config`, the
  caller through `identity`, and one query each in the new `network` and `storage` crates.
  Handlers are async. On the reference's own database it matches the recordings in JSON, XML
  and the server default (`compare --in-process --database`).
- [ ] The access check of `listCapabilities` when `domainid` names another domain.
- [x] `stapelwolk-server` serves the integration API over HTTP (`axum`): `db.properties`, the
  version gate, `integration.api.port`, the query-string-only listener of CloudStack. It
  binds to `127.0.0.1` by default, unlike CloudStack. Over HTTP it matches the recordings of
  the `capabilities` and `errors` scenarios.
- [x] Read models for `domain_view`, `account_view` and `user_view` in `stapelwolk-api`:
  row structs generated from `spec/schema/<version>.views.json` (the view column types,
  which the dump leaves out; `spec-extract db --only views`), queried as CloudStack's join
  DAOs do (`id IN (...)` in batches, unsorted).
- [x] `stapelwolk-accounting`: untagged resource limits of domains and accounts as
  `ResourceLimitManagerImpl` resolves them (own limit, ancestors below ROOT, the `max.*`
  defaults, read live; see COMPATIBILITY.md).
- [ ] Tagged limits (host and storage tags) for `listDomains` and `listAccounts`.
- [x] `listDomains` for root admins: the search (id, name, level, keyword, paging), the
  response with parents, limits, details and annotations. Matches the recordings on the
  reference database. Answered with 432 for now: other callers, the `tags` filter, domains
  with tags, `showicon` with an icon, and tagged limits.
- [ ] Record a `domains` scenario from the Java server (filters, paging, `details`, errors)
  and, on a scratch copy, one with a domain tree.
- [ ] Async UUID resolution, so `id=<uuid>` and other UUID parameters resolve over HTTP.
- [x] `listAccounts` for root admins: every branch of the search (listall, domainid and
  isrecursive, id, name, type, state, keyword on name and state, apikeyaccess, paging), the
  response with roles, limits (public IPs capped at the free addresses), users with their
  latest API key and 2FA state, and details. Matches the recordings on the reference
  database. Answered with 432 for now: other callers, `showicon` with an icon, tagged limits,
  and users with API keys while `use.secret.key.in.response` is on.
- [x] Mask `apikeyaccess` no longer (only real credentials); all scenarios recorded again
  from 350b3a9, with new `accounts` and `domains` scenarios.
- [x] `BaseListCmd.validateSpecificParameters` for every list command: `page` and
  `pagesize` only together.
- [ ] The authenticated API on port 8080 (signatures, sessions), the registry from
  `entityType` to table for UUID parameters, and the server's time zone for dates.
- [x] Specs refreshed to the commit the reference server runs (`main` at `350b3a9`).

## Phase 1: Shadow (L0)

- `core`, `crypto`, `db`, `config`, `identity` (read side), `api`.
- Serve every `list*` API read-only against a live CloudStack database.
- Run beside Java CloudStack, mirror requests and diff the responses.
- Outcome: proof that the API edge, auth, scoping and rendering are right before any write
  path exists.

## Phase 2: Control plane (L1)

- `jobs`, `events`, `runtime`, `spi`.
- Write APIs without hypervisor involvement: domains, accounts, users, roles, projects,
  offerings, settings, tags, zones/pods/clusters as records.
- Round-trip DB tests with Java CloudStack (write with one, read with the other).

## Phase 3: Simulator (L2)

- `inventory`, `agentproto`, `agentgateway`, `placement`, `compute`, `storage`, `images`,
  `network` (basic + advanced isolated), `systemvm`, `accounting`.
- Simulator hypervisor driver.
- Pass the Marvin smoke tests that run against the simulator.

## Phase 4: KVM (L3)

- KVM driver with the stock agent, NFS and Ceph RBD, virtual router, SSVM, CPVM.
- Management server clustering and failover.
- `stapelwolk-ctl` for setup and key management.

## Phase 5: Drop-in (L4)

- Declared plugin parity set (VMware, XenServer/XCP-ng, main storage and network vendors,
  LDAP/SAML/OAuth, 2FA, backup, KMS, CKS).
- `stapelwolk-usage`.
- Schema upgrades with Stapelwolk's own scheme, so that Stapelwolk can follow new
  CloudStack releases without CloudStack's upgrade code (see
  [ADR 0001](adr/0001-cloudstack-baseline.md)).
- Other database engines, starting with PostgreSQL, each with `stapelwolk-migrate` support in
  both directions ([ADR 0004](adr/0004-engine-migration-tool.md)).
- `stapelwolk-*` packages that provide, replace and conflict with `cloudstack-management`,
  keeping its paths and ports ([ADR 0007](adr/0007-licence-and-trademarks.md)).
- Stretch: mixed Java/Stapelwolk clusters for rolling migration.
