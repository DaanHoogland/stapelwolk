# Modules

This is a proposed Cargo workspace layout. Crate names are `stapelwolk-<name>` and live in
`crates/<name>`. Drivers are `stapelwolk-<kind>-<name>` and live in `drivers/<kind>/<name>`.
Each element of a name is a single word; see [ADR 0006](adr/0006-naming.md).

## Starting set

These crates are enough to reach compatibility level **L0 (shadow)** and to begin **L1**. They
fix the foundations that are expensive to change later: the specs, the DB access, the API
edge and the extension contract. Domain logic comes after them.

| # | Crate | Responsibility | Why first |
|---|---|---|---|
| 1 | `spec` (data) + `xtask spec-extract` | Machine-readable CloudStack contracts: API commands and responses (from `listApis` and apidocs), agent command catalogue (from `core/`), schema snapshot, setting catalogue | Everything else is generated from or tested against it |
| 2 | `core` | Shared types: internal id + UUID pairs, `Scope`, pagination, resource states, `CsError` with CloudStack error codes | Shared vocabulary for every crate |
| 3 | `crypto` | DB value encryption in both CloudStack formats, password hash formats, API signature checks, key loading | Needed just to read the DB and authenticate |
| 4 | `db` | Pool, transactions, schema-version gate, ownership guard (a crate may only query the tables it declares), soft-delete and UUID helpers | Base for every repository |
| 5 | `config` | ConfigKey equivalent: typed, scoped settings over `configuration` and the `*_details` tables, dynamic reload, declarations from crates and extensions | Nearly every behaviour depends on a setting |
| 6 | `runtime` | Service registry, lifecycle (start, run, stop), extension host (in-process registry, out-of-process supervisor), health | The composition model |
| 7 | `spi` | Extension point traits and capability types. Starts with `Authenticator`, `HypervisorDriver` and `EventSink` | Fixes the extension contract early |
| 8 | `api` | HTTP edge: command dispatch from the spec, parameter parsing, signature and session auth, role checks, JSON/XML rendering, `listApis`, async job responses, error mapping | The main external boundary, and the L0 deliverable |
| 9 | `identity` | Domains, accounts, users, projects, roles and rules, API keys, sessions, built-in password authenticator | Every API call needs it |
| 10 | `jobs` | `async_job` compatible job store, executor, `queryAsyncJobResult`, persisted orchestration steps, claiming jobs from dead peers | Every write API that is async |
| 11 | `events` | Outbox, in-process bus, `event` and `alert` tables, sink dispatch | Decoupling mechanism between contexts |
| 12 | `conformance` (test crate) | Scenario runner using cloudstack-rs against Java CloudStack and Stapelwolk, response normalisation and diffing | Proves each step |
| 13 | `server` (binary) | Composes everything, reads `/etc/cloudstack/management`, serves the stock UI | Something to run |

## Next

To reach L2 (simulator) and L3 (KVM):

| Crate | Responsibility |
|---|---|
| `inventory` | Zones, pods, clusters, hosts, capacity, dedication, maintenance |
| `agentproto` | Port 8250 framing, Gson codec with the Java class-name registry, TLS and agent certificate provisioning |
| `agentgateway` | Agent connections, ping and status, request/answer routing, agent load balancing and transfer between management servers |
| `cluster` | `mshost` registration, heartbeat, peer messaging, failover |
| `placement` | Planners, allocators, affinity processors, DRS, as pure functions over a capacity snapshot |
| `compute` | Instance lifecycle and state machine, offerings, userdata, VM snapshots, instance groups, affinity groups |
| `storage` | Primary pools, volumes, snapshots, disk offerings, data motion |
| `images` | Templates, ISOs, store copies, direct download |
| `network` | Networks, VPCs, IPs, firewall, NAT, LB, ACLs, security groups, offerings, IPv6, routing |
| `systemvm` | SSVM, CPVM and virtual router lifecycle, router configuration documents, console tokens |
| `accounting` | Resource limits and counts, usage events |
| `governance` | Resource tags, details, annotations |
| `ha` | VM HA, host HA, fencing |
| `drivers/hypervisor/simulator` | First driver. Makes L2 testable without hardware |
| `drivers/hypervisor/kvm` | Talks to the stock KVM agent |
| `drivers/storage/nfs`, `drivers/storage/rbd` | First primary and image storage drivers |
| `drivers/network/virtualrouter` | Default network provider |

## Later

- Contexts: `backup`, `kms`, `quota`, `metrics`, `oobm`, `objectstorage`, `gpu`
- Applications on top of the domain: `kubernetes` (CKS), `autoscale`, `webhooks`
- Binaries: `stapelwolk-usage` (usage server), `stapelwolk-ctl` (setup and key tools),
  `stapelwolk-migrate` (moves a database between engines, see
  [ADR 0004](adr/0004-engine-migration-tool.md))
- Drivers, roughly in order of demand: `vmware`, `xen` (XenServer/XCP-ng), `external`
  (script extensions); storage `linstor`, `storpool`, `powerflex`, `ontap`, `s3`; network
  `nsx`, `netris`, `tungsten`; auth `ldap`, `saml`, `oauth`, `totp`; events `kafka`,
  `rabbitmq`

## Dependency rules

Each crate declares a layer in its `Cargo.toml`, and `cargo xtask check-deps` enforces:

| Layer | Crates | May depend on |
|---|---|---|
| `foundation` | core | nothing |
| `platform` | crypto, db, config, runtime, events, jobs | foundation, platform |
| `spi` | spi | foundation, platform |
| `driver` | drivers/* | foundation, platform, spi |
| `domain` | identity, inventory, compute, ... | foundation, platform, spi, domain |
| `edge` | api, agentgateway | foundation, platform, spi, domain |
| `app` / `test` | server, usage, ctl / conformance | everything below them; test crates also the `app` crates they drive |
| `build` | codegen | nothing; any crate may use it as a build dependency, none as a normal dependency |

Each domain crate is split as `<name>` (public trait, commands, events, DTOs) and
`<name>-impl` (repositories, logic) only once a second implementation or a cycle makes that
necessary. Until then, a module boundary with `pub(crate)` is enough.

## Mapping from CloudStack modules

| CloudStack | Stapelwolk |
|---|---|
| `api/` (Cmd and Response classes) | `spec` + generated code in `api`; logic moves to the domain crates |
| `server/` managers | split over the domain crates by bounded context |
| `engine/orchestration`, `engine/storage` | `compute`, `storage` and `jobs` orchestration plans |
| `engine/schema` (VO, DAO, SQL) | repositories inside the owning crates; `spec/schema` |
| `framework/{config,db,jobs,events,cluster,ca,security}` | `config`, `db`, `jobs`, `events`, `cluster`, `crypto`, `agentproto` |
| `framework/extensions`, `plugins/hypervisors/external` | `spi` + script tier + `drivers/hypervisor/external` |
| `plugins/*` | `drivers/*` |
| `core/` (agent commands) | `spec/agent` + `agentproto` |
| `usage/` | `stapelwolk-usage` |
| `ui/` | unchanged, served by `server` |
| `agent/`, `systemvm/` | unchanged, reused as is |
