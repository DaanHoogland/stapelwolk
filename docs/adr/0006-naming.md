# 0006: Crate naming

## Context

The workspace names every package `stapelwolk-<name>` and keeps short directory names
(`crates/core`). Open question 10 asked whether to keep the prefix everywhere or to give
internal crates short names and prefix only the published ones. Drivers and the split of
domain crates (`<name>-impl`, see [MODULES.md](../MODULES.md)) also needed names.

Things that constrain the choice:

- Short names collide. `core` is Rust's built-in library; a crate or dependency named `core`
  shadows it and breaks macro-generated `::core::` paths. `api`, `db`, `config`, `events`,
  `jobs` and `runtime` are taken on crates.io.
- The set of published crates is not small or fixed: out-of-tree drivers need `spi` and,
  through it, `core`.
- Cargo package names allow only letters, digits, `-` and `_`. crates.io treats `-` and `_`
  as the same, and in Rust code every `-` becomes `_`. So `-` is the only usable separator,
  and a name like `stapelwolk-network-virtual-router` does not show where one element ends
  and the next begins.

## Decision

- **Prefix**: every package is named `stapelwolk-...`. Directories drop the prefix.
- **One word per element**: `-` only separates elements. A name of several words is written
  as one word. For drivers, use CloudStack's own provider or type name in lowercase where one
  exists (`VirtualRouter` becomes `virtualrouter`, the `RBD` pool type becomes `rbd`).
- **Forms**:

  | What | Package | Directory |
  |---|---|---|
  | Platform, domain and edge crates | `stapelwolk-<name>` | `crates/<name>` |
  | A domain crate's implementation, once split | `stapelwolk-<name>-impl` | `crates/<name>-impl` |
  | Build-time crates | `stapelwolk-<name>`, such as `stapelwolk-codegen` | `crates/<name>` |
  | Drivers | `stapelwolk-<kind>-<name>`, such as `stapelwolk-hypervisor-kvm`, `stapelwolk-storage-nfs`, `stapelwolk-network-virtualrouter` | `drivers/<kind>/<name>` |
  | Binaries | Same as their package: `stapelwolk-server`, `stapelwolk-usage`, `stapelwolk-ctl`, `stapelwolk-migrate` | `crates/<name>` |

  `<kind>` is one of a fixed set of single words: `hypervisor`, `storage`, `network`, `auth`,
  `events`. It is part of a driver's name because the same name can occur under several kinds
  (`nfs` and `s3` for primary and image storage, `external` for hypervisors and scripts).
- **Renames** of planned names that broke the rule:

  | Was | Now |
  |---|---|
  | `agent-proto` | `agentproto` |
  | `agent-gateway` | `agentgateway` |
  | `object-storage` | `objectstorage` |
  | `drivers/network/virtual-router` | `drivers/network/virtualrouter` |
  | `drivers/storage/ceph-rbd` | `drivers/storage/rbd` |

- **Build tooling** stays `xtask`, run as `cargo xtask <command>`. It is the usual Rust name
  for this pattern, it is never published, and it cannot be confused with the operator tools
  (`stapelwolk-ctl`, `stapelwolk-migrate`) or with jobs and tasks in the domain.

## Consequences

- Publishing a crate later is a change to its `publish` setting, not a rename.
- In code the names are long (`stapelwolk_core::DbId`). `use` declarations handle that.
  Dependencies are not renamed to short names in `Cargo.toml`.
- Some joined words (`agentproto`, `agentgateway`) read less easily than their dashed form,
  in exchange for names that always split cleanly into elements.
- The installed service name (`stapelwolk-server` or CloudStack's `cloudstack-management`) is
  a packaging question, separate from crate names.
