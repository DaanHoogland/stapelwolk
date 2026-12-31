# Contributing

## Layout

```
crates/<name>          platform, domain and edge crates (stapelwolk-<name>)
drivers/<kind>/<name>  extension implementations (stapelwolk-<kind>-<name>)
spec/                  CloudStack contracts extracted from the reference release
xtask/                 build tooling (spec extraction, dependency-rule checks)
docs/                  design documents and ADRs
```

Each element of a crate name is one word: `-` only separates elements, so a name of several
words is joined (`virtualrouter`, not `virtual-router`). See
[docs/adr/0006-naming.md](docs/adr/0006-naming.md).

`xtask/` follows the [cargo xtask](https://github.com/matklad/cargo-xtask) pattern: project
automation written as a Rust binary in the workspace, run as `cargo xtask <command>` through
the alias in `.cargo/config.toml`. It is never published.

## Rules

- Respect the dependency rules in [docs/MODULES.md](docs/MODULES.md). A domain crate never
  depends on another domain's implementation, and a driver never depends on a domain crate.
- A crate only queries the tables it owns. Read models for the API are owned by `api`. A
  crate declares its tables in `[package.metadata.stapelwolk]`, for example
  `tables = ["cloud.configuration"]`, uses them through `stapelwolk_db::tables`, and
  `cargo xtask check-tables` enforces this.
- No hypervisor, storage or network vendor checks in core code. Add a capability to the
  `spi` trait instead.
- A change that touches an external boundary (API, schema, agent protocol, settings) needs a
  conformance test that compares Stapelwolk with the reference CloudStack.
- Every crate declares its layer in `[package.metadata.stapelwolk]` (`foundation`, `platform`,
  `spi`, `domain`, `driver`, `edge`, `app` or `test`). `cargo xtask check-deps` enforces the
  dependency rules from those layers.
- Every Rust file starts with `// SPDX-License-Identifier: Apache-2.0`
  (`cargo xtask check-headers`).
- Add a dependency on another workspace crate only once the code uses it. Cargo warns about
  unused ones.
- Keep issue and PR numbers out of code comments. They belong in commit messages and PRs.
- Sign off every commit (`git commit -s`). The `Signed-off-by` line certifies the
  [Developer Certificate of Origin](https://developercertificate.org): that you have the
  right to contribute the change under the project's licence.
- Refer to CloudStack as "Apache CloudStack" on first use, as a description of what
  Stapelwolk is compatible with. Never use it in product, package or domain names
  ([ADR 0007](docs/adr/0007-licence-and-trademarks.md)).

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo xtask check          # check-deps + check-headers + check-tables
```

CI (`.github/workflows/ci.yml`) runs these, plus `cargo check` on the minimum Rust version,
`cargo deny check` (dependency licences, advisories and sources, configured in `deny.toml`),
the sign-off check (`.github/scripts/check-signoff.sh <base> <head>`), and a load of
`spec/schema` into each supported database version.

## Database tests

The tests of `stapelwolk-db`, `stapelwolk-config`, `stapelwolk-identity`,
`stapelwolk-accounting`, `stapelwolk-api` (its read models) and `stapelwolk-server` (the
composed handlers) against a real database are ignored by default. Point them at a MySQL or MariaDB with the CloudStack schema; they only
read, unless `STAPELWOLK_TEST_DATABASE_WRITE=1` allows tests that insert rows (with high ids)
and delete them again; do not allow writes against a CloudStack database in use. A read-only run:

```sh
STAPELWOLK_TEST_DATABASE_URL=mysql://root@127.0.0.1:3306/cloud \
    cargo test -p stapelwolk-db -p stapelwolk-config -p stapelwolk-identity -p stapelwolk-accounting -p stapelwolk-api -p stapelwolk-server --test mysql -- --ignored
```

CI runs them, with writes, against every supported engine version.

## Generated code

`stapelwolk-codegen` generates code from `spec/` in the `build.rs` of the crates that use it;
nothing generated is committed. Its snapshot tests compare the output for the fixtures in
`crates/codegen/tests/fixtures` with `crates/codegen/tests/snapshots`. After an intended
change to the generator, update the snapshots and review the diff:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p stapelwolk-codegen
```

## Conformance

`stapelwolk-conformance` replays the scenarios in `crates/conformance/scenarios` against a
server and compares the replies with `crates/conformance/recordings`, recorded from a
reference CloudStack. Requests go unauthenticated to CloudStack's integration API
(`integration.api.port`), or are signed when `CONFORMANCE_API_KEY` and
`CONFORMANCE_SECRET_KEY` are set.

```sh
cargo run -p stapelwolk-conformance -- record  --url http://localhost:8096/client/api
cargo run -p stapelwolk-conformance -- compare --url <target API URL> [--only <scenario>]
```

Recordings are normalised: UUIDs become `<uuid-N>`, dates `<date>`, credentials
`<redacted>` and local paths `<env>`. Each records the reference's URL and version.

`compare --in-process` runs the scenarios against Stapelwolk's API layer directly, without
HTTP. Scenarios it passes completely are listed in `crates/conformance/tests/in_process.rs`
and checked by `cargo test`; add a scenario there once it passes.

With `--database <URL>`, the in-process handlers run on that database. Pointed at the
reference's own database, they must reproduce its recordings:

```sh
cargo run -p stapelwolk-conformance -- compare --in-process \
    --database mysql://root@127.0.0.1:3306/cloud
STAPELWOLK_REFERENCE_DATABASE_URL=mysql://root@127.0.0.1:3306/cloud \
    cargo test -p stapelwolk-conformance --test reference_database -- --ignored
```

## Running the server

`stapelwolk-server` reads CloudStack's `db.properties` and serves the integration API on the
database's `integration.api.port`, on `127.0.0.1` by default:

```sh
cargo run -p stapelwolk-server -- --db-properties /etc/cloudstack/management/db.properties \
    [--integration-port 8096] [--integration-bind 127.0.0.1]
cargo run -p stapelwolk-conformance -- compare --url http://127.0.0.1:8096/client/api
```

Do not run it on the same port as a Java management server.

## Specs

`spec/` is generated. To refresh it or add a version, run `cargo xtask spec-extract`; see
[spec/README.md](spec/README.md).

## Design decisions

Larger decisions are recorded as ADRs in `docs/adr/NNNN-title.md`. Use the short form:
context, decision, consequences. Open items are in
[docs/OPEN-QUESTIONS.md](docs/OPEN-QUESTIONS.md).
