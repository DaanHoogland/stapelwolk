# 0005: Generate the API's shape from the spec at build time, write its behaviour by hand

## Context

The public API is the main compatibility boundary. `spec/api/24.0.0` describes it
completely enough to generate code from:

| | Count | Notes |
|---|---|---|
| Command classes | 1061, for 997 API names | 64 names have several classes (user and admin variants with different roles and parameters) |
| Async commands | 427 | A flag per command |
| Parameters | 8807 | 11 type codes (`STRING`, `UUID`, `BOOLEAN`, `INTEGER`, `LONG`, `MAP`, `LIST`, `DATE`, `DOUBLE`, `OBJECT`, `SHORT`) with `required`, length and validations |
| Map parameters | 246 | Mostly a raw `Map`. CloudStack parses all of them the same way (`details[0].key=...`); the meaning is up to the command |
| Response classes | 366, with 3857 fields | Serialized names and Java types; 144 distinct types, mostly primitives, `Date`, nested responses and lists or sets of them |
| Role-restricted / sensitive response fields | 22 / 17 | Flags in the spec |
| Commands with a `Restricted` response view | 95 | Flag in the spec |
| Java enum types in responses | 28 | Serialized as their name |
| Response fields without `@Param` | 13 | Two Cisco plugins |

What the spec does not hold are the response **object names**: the element name in
`{"listvirtualmachinesresponse": {"count": 1, "virtualmachine": [...]}}`. Java sets them in
code with `setObjectName(...)`, in 493 calls with about 260 distinct literal names.

Writing the parameter and response types by hand would be a second copy of the spec, kept in
line by review only.

Generated code can be committed (with a CI check that it is current) or produced at build
time. Committing gives reviewable diffs of the generated code and builds that do not need the
generator. But the spec is already committed, so every API change is already reviewable as a
spec diff. Committed output would be a second, far larger copy of the same change (on the
order of 100,000 lines), could drift from the spec or be edited by hand, and would turn every
generator change into a diff over all of it.

## Decision

**Generated at build time.** A `stapelwolk-codegen` crate holds the generator. The `build.rs`
of `stapelwolk-api` runs it on `spec/api` and includes the output from `OUT_DIR`. The
generated code is not committed. The spec is the only source of truth.

What is generated:

- A parameter struct and a parser for every command class: case-insensitive names, map and
  list parameters, `required`, lengths and validations.
- The dispatch table: API name, async flag, the roles from `authorized`, and the choice
  between user and admin variants the way Java makes it.
- The `listApis` data.
- A struct for every response class, with its serialized names, omitted nulls, nested types,
  enums as strings, and the role-restricted and sensitive markers.

**Hand-written**:

- Command behaviour: generated dispatch calls a handler trait, implemented per command in the
  owning domain crate. A command without an implementation returns a CloudStack-shaped
  error, so commands can be added one at a time.
- Filling in responses: domain logic and the queries over the `*_view` tables
  ([ADR 0003](0003-data-access.md)).
- The registry from `entityType` (such as `ZoneResponse`) to the table that resolves a UUID
  parameter.
- Exceptions the spec cannot express, such as the 13 fields without `@Param`, in a small
  table the generator reads.

**Object names** are added to the spec: the extractor collects the literal
`setObjectName(...)` values per command, the rest are listed by hand, and the conformance
tests check all of them against Java CloudStack.

**Reviewing generator changes**: snapshot tests in `stapelwolk-codegen` cover a set of
representative commands and responses (an async command, a command with user and admin
variants, one with map parameters, a nested response). A change to the generator shows up as
a small snapshot diff. `cargo xtask codegen --out <dir>` writes the full output for reading
or debugging, outside the repository.

## Consequences

- The spec is the only committed form of the contract. Refreshing it, or moving to a new
  CloudStack release, is reviewed as a spec diff.
- There is no regeneration step for contributors to forget, and no CI check for stale
  generated files.
- `stapelwolk-api` has build dependencies on `stapelwolk-codegen` and a JSON parser, and its
  `build.rs` reruns only when the spec or the generator changes.
- Compiler errors in generated code point into `OUT_DIR`. The snapshot tests and
  `xtask codegen --out` are the way to read that code.
- Parity of names, types and flags is enforced by the generator. The conformance tests can
  concentrate on behaviour and on the hand-written parts.
- `stapelwolk-codegen` is a build-time crate. `xtask check-deps` needs a layer for it that
  other crates may use as a build dependency only.
- The database identifiers from ADR 0003 are generated the same way, by a `build.rs` in
  `stapelwolk-db` that reads `spec/schema`.
