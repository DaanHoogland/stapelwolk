# Architecture

## Principles

1. **The outside is fixed, the inside is free.** The CloudStack boundaries listed in
   [COMPATIBILITY.md](COMPATIBILITY.md) are contracts. Everything behind them can be
   reorganised. The CloudStack module layout (`api/`, `server/`, `engine/`, `plugins/`) is not
   carried over.
2. **Bounded contexts own their data.** Each functional area (identity, inventory, compute,
   storage, network, ...) is a crate that owns a set of tables. Only that crate reads or writes
   those tables. Other crates go through its service trait or react to its events. CloudStack's
   habit of injecting any DAO anywhere is what makes it hard to change, and Stapelwolk does
   not repeat it.
3. **No driver specifics in the core.** The core never has code like
   `if hypervisor == VMware`. Differences between hypervisors, storage systems and network
   providers are expressed as capabilities that a driver declares, and as calls through
   extension traits.
4. **References by id.** Contexts refer to each other's entities by id only, never by sharing
   structs or joining across ownership boundaries in SQL. Read models for the API, such as the
   CloudStack `*_view` tables, are the one exception and are owned by the API layer.
5. **Orchestration is explicit.** Long operations such as deploying a VM, migrating it or
   creating a snapshot are written as persisted step sequences with compensating actions, not
   as deep call chains with partial cleanup in `finally` blocks.
6. **Contracts are data.** API commands, response fields, agent commands and the DB schema
   are described in `spec/`, extracted from a reference CloudStack. Code is generated from or
   checked against those specs. Code is generated at build time and not committed, so the
   spec is the only source of truth ([ADR 0005](adr/0005-generated-api-types.md)).

## Layers

```
            ┌──────────────────────────────────────────────────────────────┐
  edge      │  api (HTTP /client/api, UI static files, SAML/OAuth endpoints)│
            │  agentgateway (port 8250)    cluster (peer MS)   event sinks │
            └───────────────┬──────────────────────────────────────────────┘
                            │  commands / queries
            ┌───────────────▼──────────────────────────────────────────────┐
  domain    │ identity  inventory  compute  placement  storage  network    │
            │ images  systemvm  ha  backup  kms  usage  quota  ...         │
            └───────────────┬──────────────────────────────────────────────┘
                            │  extension traits (spi)
            ┌───────────────▼──────────────────────────────────────────────┐
  drivers   │ hypervisor: kvm, vmware, xen, simulator, external            │
            │ storage: nfs, rbd, linstor, storpool, ...                    │
            │ network: virtualrouter, nsx, netris, tungsten, ...           │
            │ auth: ldap, saml, oauth, totp ...                            │
            └──────────────────────────────────────────────────────────────┘
  platform    runtime · config · db · crypto · jobs · events · locks · telemetry
```

- **Platform** crates have no CloudStack domain knowledge beyond the shared tables they
  manage (`configuration`, `async_job`, `event`, `mshost`, ...).
- **Domain** crates depend on platform crates and on other domains' *service traits* only.
  They never depend on another domain's implementation crate.
- **Drivers** depend on `spi` and platform crates only. They never depend on domain crates.
- **Edge** crates translate the external protocols into domain commands and queries.
- **Binaries** (`stapelwolk-server`, `stapelwolk-usage`, `stapelwolk-ctl`) compose the crates.
  The composition is the only place that knows every implementation.

The dependency rules are checked in CI (for example with `cargo deny`, or a small `xtask`
that reads `cargo metadata`).

## Bounded contexts

| Context | Owns (CloudStack terms) |
|---|---|
| identity | domains, accounts, users, projects, roles and permissions, API keys, sessions, 2FA, auth providers |
| inventory | zones, pods, clusters, hosts, capacity, dedication, maintenance, out-of-band management |
| compute | instances and their state machine, service offerings, userdata, instance groups, affinity groups, VM snapshots, autoscale |
| placement | deployment planners, host and storage-pool allocators, affinity processors, DRS. Pure decision logic with no side effects |
| storage | primary pools, volumes, snapshots, disk offerings, image stores, object storage, data motion |
| images | templates and ISOs, their copies on stores, direct download |
| network | networks, VPCs, IP addresses, firewall, port forwarding, NAT, load balancing, ACLs, security groups, network offerings, IPv6, routing, DNS |
| systemvm | SSVM, CPVM and virtual router lifecycle, console access tokens |
| ha | VM HA, host HA, fencing |
| backup | backup offerings and providers |
| kms | key management for volume encryption |
| accounting | resource limits and counts, usage events, quota |
| governance | events, alerts, annotations, resource tags, resource details |

Kubernetes Service (CKS), metrics and similar higher-level features are **applications on
top of the domain**. They use public service traits the same way an external client uses the
API.

## How modules interact

- **Commands and queries** go through a context's service trait (`ComputeService`,
  `NetworkService`, ...). Callers hold an `Arc<dyn Trait>` from the runtime registry.
- **Domain events** (for example `InstanceExpunged` or `IpReleased`) are written to a
  transactional outbox in the same DB transaction as the state change. They are then
  delivered to in-process subscribers, the CloudStack `event` table and external sinks such as
  Kafka, RabbitMQ and webhooks. Side effects like usage records and resource counts subscribe
  to events instead of being called inline.
- **Async jobs** keep CloudStack's model: an API call creates an `async_job` row and returns a
  `jobid`, and clients poll `queryAsyncJobResult`. Inside, a job runs an orchestration plan
  whose steps are persisted, so another management server can resume or clean it up.
- **Locks** use the same mechanisms as CloudStack (MySQL named locks and the `op_*` tables),
  so Stapelwolk and a Java management server can agree on them during migration.

## Technology baseline

The [open questions](OPEN-QUESTIONS.md) list what is still undecided. The working
assumptions are:

- `tokio` async runtime, `axum` for HTTP, `rustls` for TLS
- `sqlx` with `sea-query`, engine agnostic, MySQL/MariaDB first, with table and column
  names generated from `spec/schema` ([ADR 0003](adr/0003-data-access.md))
- `tracing` for logs and spans, with log ids that mirror CloudStack's `logid`
- `serde` throughout, plus custom serializers where CloudStack's Gson format needs them
