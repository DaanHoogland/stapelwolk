# Stapelwolk

*Stapelwolk* is Dutch for a cumulus cloud. Read literally it is *stapel* (stack) + *wolk*
(cloud).

Stapelwolk is a management server for Infrastructure-as-a-Service clouds, written in Rust. It
aims to be a **drop-in replacement for the
[Apache CloudStack](https://cloudstack.apache.org) management server**: same API, same
database, same agents and system VMs, same UI. Inside, it is organised differently. It puts
the emphasis on:

- **Extensions first.** Hypervisors, storage, network providers, authenticators, allocators
  and event sinks all plug in through small, versioned contracts. A driver can be built in,
  run as a separate process, or be a script.
- **Decoupled modules.** Each functional area owns its data and talks to the others only
  through service interfaces and domain events. Hypervisor, storage or network specifics stay
  in their drivers and do not leak into the core.
- **Verifiable compatibility.** The CloudStack contracts (API, schema, agent protocol) are
  stored in this repository as machine-readable specs. They are checked against a real
  CloudStack, so that being a drop-in replacement is something tests prove.

> Status: design phase. The Cargo workspace contains the starting crates as skeletons
> (`cargo build`, `cargo test`, `cargo xtask check`). These documents set out the intent, the
> boundaries and the first modules.

## What "drop-in" means

An operator stops the CloudStack management server, starts Stapelwolk on the same host with
the same `/etc/cloudstack/management` configuration, and everything keeps working:

| Boundary | Kept as is |
|---|---|
| Public API | `/client/api`: commands, parameters, signatures, sessions, JSON/XML responses, async jobs, error codes |
| UI | The stock CloudStack Vue UI, served unchanged |
| Database | The `cloud` and `cloud_usage` MySQL schemas of the targeted CloudStack release. Data stays readable by Java CloudStack, so switching back is possible |
| Hosts | The existing `cloudstack-agent` on KVM hosts, connecting on port 8250 |
| System VMs | The stock SSVM, CPVM and virtual router templates and scripts |
| Integrations | Event bus messages, webhooks, usage records, CloudMonkey, Terraform, the Kubernetes provider |

See [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) for the full contract and how it is
tested.

## Documents

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Principles, layers, bounded contexts, how modules interact |
| [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) | Each external boundary, what must match, compatibility levels |
| [docs/EXTENSIONS.md](docs/EXTENSIONS.md) | Extension points and the in-process, out-of-process and script tiers |
| [docs/MODULES.md](docs/MODULES.md) | Proposed crates, their responsibilities, and which ones come first |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Phases from read-only shadow mode to full replacement |
| [docs/OPEN-QUESTIONS.md](docs/OPEN-QUESTIONS.md) | Decisions still to make |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Conventions for working on the code |

## Related projects

- [cloudstack-rs](https://github.com/DaanHoogland/cloudstack-rs): async Rust client for the
  CloudStack API. Stapelwolk uses it to drive conformance tests against both servers.
- [cmk-rs](https://github.com/DaanHoogland/cmk-rs): Rust port of CloudMonkey.

## Trademarks

Apache CloudStack, CloudStack and Apache are trademarks of the Apache Software Foundation.
Stapelwolk is an independent project. It is not affiliated with or endorsed by the ASF.
"CloudStack compatible" here means it implements the published CloudStack interfaces.

## License

Apache License 2.0, see [LICENSE](LICENSE).
