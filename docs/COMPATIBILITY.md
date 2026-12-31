# Compatibility contract

Stapelwolk targets **one pinned CloudStack release at a time**, starting with 24.0.0
([ADR 0001](adr/0001-cloudstack-baseline.md)). Older releases are out of scope: an
installation upgrades CloudStack to 24.0.0 first, then switches to Stapelwolk. Later
releases are followed with Stapelwolk's own upgrade scheme instead of CloudStack's upgrade
code. Each boundary below has to behave exactly like the targeted release does. A list like this is only useful
if it is tested, so every row names how it will be verified.

## 1. Public API

| Aspect | Must match |
|---|---|
| Endpoint | `GET`/`POST /client/api`, plus `/client/` for the UI and the SAML/OAuth login endpoints |
| Commands | Every command of the target release with the same names, parameters, types, required flags, defaults, length limits and `since` versions. `listApis` returns the same metadata, which CloudMonkey and cloudstack-rs depend on |
| Parameter parsing | Case-insensitive names, map parameters (`details[0].key=...`), list parameters, UUID-or-id resolution, `page`/`pagesize`, `listall`, `projectid=-1` |
| Authentication | API key + HMAC signature, `signatureVersion=3` with `expires`, session login with `sessionkey` and cookie, domain-scoped login, 2FA flow, SAML, OAuth, LDAP |
| Authorisation | Role types and dynamic roles with rule ordering, project roles, the domain hierarchy and account scoping that list APIs apply |
| Responses | Exact JSON and XML shapes: `<command>response` wrapper, lowercase field names, `count`, omitted nulls, date format, nested objects, `jobid`/`jobstatus`/`jobresult` |
| Errors | HTTP status, `errorcode`, `cserrorcode` and the error text patterns clients match on |
| Async jobs | `queryAsyncJobResult` semantics, job status values, `listAsyncJobs` |

**Verification**: a spec of every command and response field, extracted from the reference
CloudStack, lives in `spec/api/<version>/`. Conformance tests use cloudstack-rs to replay
scenarios against Java CloudStack and Stapelwolk with the same database snapshot, then diff
the normalised responses.

## 2. Database

- Stapelwolk reads and writes the existing `cloud` and `cloud_usage` schemas of the target
  version. It refuses to start when the `version` table says otherwise. Moving to a later
  CloudStack release uses Stapelwolk's own upgrade scheme, whose result must match
  CloudStack's own upgrade, see the roadmap.
- **Rows must stay valid for Java CloudStack.** That is what makes switching back possible.
  It covers:
  - encrypted columns and configuration values, in both encryptor formats CloudStack uses,
    keyed from `/etc/cloudstack/management/key` and `db.properties`
  - password hashes (the user authenticator chain and its stored formats)
  - JSON blobs that carry Java class names, such as `async_job.job_cmd_info`,
    `async_job.job_result` and `vm_work_job`
  - state machine values, `removed` soft deletes, `uuid` columns, resource counts and the
    capacity tables
- The `*_view` SQL views remain the source for list API responses.

**Verification**: the schema snapshot is in `spec/schema/<version>.sql`, and sqlx checks
queries against it. Round-trip tests write a row with Stapelwolk and have the reference Java
DAO read it back, and the other way round.

## 3. Agent protocol (port 8250)

- TLS on port 8250. Certificates come from CloudStack's CA framework: the root CA and
  keystores live in the DB, and agents receive them through `setupCertificate` and related
  commands.
- The binary request/response header, sequence numbers and flags, and the
  `Request`/`Response` framing.
- Payloads are Gson JSON in which **every command and answer is keyed by its Java class name**
  (`{"com.cloud.agent.api.StartCommand": {...}}`). Stapelwolk keeps a registry that maps these
  names to Rust types.
- Startup commands, ping and host status, `ReadyCommand`, and agent transfer and load
  balancing between management servers.
- This covers both the KVM agent and the Java agents inside the SSVM and CPVM.

**Verification**: the agent command catalogue (class names, fields and types) is extracted
from CloudStack's `core/` module into `spec/agent/<version>/`. Golden tests use
captured traffic from a reference cluster.

## 4. System VMs and virtual routers

- Stock systemvm templates, `/etc/cloudstack-release` version checks and template
  registration.
- Virtual router configuration through the same JSON documents and scripts (applied by the KVM
  agent over link-local SSH, or directly for other hypervisors).
- Console proxy access tokens and URLs as the CPVM expects them.
- Upload and download URLs for the SSVM.

## 5. Management server cluster

- `mshost` registration, heartbeats, `mshost_peer`, and taking over agents and jobs from a
  failed peer.
- **Mixed clusters** (Java and Stapelwolk management servers at the same time, for rolling
  migration) are a stretch goal. They need the peer HTTP protocol on port 9090 as well.

## 6. Deployment and operations

- Configuration: `/etc/cloudstack/management/{db.properties,server.properties,key}`.
- Ports: 8080 and 8443 (API and UI), 8250 (agents), 9090 (cluster), 8096 (integration port,
  off by default).
- Global, zone, cluster, account, domain, storage pool and image store settings, with the
  same names, scopes, defaults and dynamic behaviour.
- `stapelwolk-ctl` covers what `cloudstack-setup-databases`, `cloudstack-setup-management`
  and the encryption key changer do.

## 7. Integrations

- Event bus payloads (Kafka, RabbitMQ, in-memory, webhooks) with the same event types and
  JSON fields.
- Usage: the same `usage_event` rows, so the Java usage server can keep running until
  `stapelwolk-usage` replaces it.
- Prometheus exporter metric names.

## Deliberate differences

Where Stapelwolk behaves differently from CloudStack on purpose. Each is a change no client
should depend on, made because CloudStack's behaviour is unsafe or not wanted there either.

| Where | CloudStack | Stapelwolk | Why |
|---|---|---|---|
| Integration API (`integration.api.port`) | Listens on every interface | Listens on `127.0.0.1` unless `--integration-bind` says otherwise | It runs every request as root admin, without authentication |
| Default resource limits (`max.domain.*`, `max.account.*`, `max.project.*`) | Read once at start-up; a change needs a restart | Read when a limit is resolved | Operators restart after a change anyway; the restart is not wanted behaviour |
| Maximum page size of list commands (`default.page.size`) | Read once at start-up | Read per request | As for the resource limits |

## Compatibility levels

These levels are the milestones in [ROADMAP.md](ROADMAP.md).

| Level | Meaning |
|---|---|
| **L0 shadow** | Read-only list APIs against a live CloudStack DB, running alongside Java CloudStack, with diffs reported |
| **L1 control plane** | Write APIs that need no hypervisor: accounts, domains, roles, offerings, tags, settings |
| **L2 simulator** | Full orchestration against the simulator hypervisor, passing CloudStack's Marvin smoke tests |
| **L3 KVM** | Real KVM hosts with the stock agent, system VMs and virtual routers |
| **L4 drop-in** | Feature parity for a declared set of plugins, plus the switch-back guarantee |
