# Extensions

Extending CloudStack today means writing a Java plugin that is compiled into the management
server, wired through Spring XML and `module.properties`, and free to reach into any DAO.
Stapelwolk makes extensions the main way the system grows. Most of the "built-in" features
are themselves extensions.

## Extension points

Each extension point is a small trait in an `spi` crate, with a declared **capability set**
and a **contract version**.

| Extension point | Examples | Replaces in CloudStack |
|---|---|---|
| `HypervisorDriver` | kvm, vmware, xen, simulator, external | `HypervisorGuru`, `ServerResource`, discoverers |
| `PrimaryStorageDriver` | nfs, ceph-rbd, linstor, storpool, powerflex, ontap | `PrimaryDataStoreDriver`, lifecycle, provider |
| `ImageStoreDriver` | nfs, s3, swift | image store providers |
| `ObjectStoreDriver` | minio, ceph | object store providers |
| `NetworkProvider` | virtual-router, nsx, netris, tungsten, ovs | `NetworkElement` and its `*ServiceProvider` sub-interfaces |
| `IpamProvider` / `DnsProvider` | internal, external DNS | parts of the network elements |
| `Authenticator` | password, ldap, saml, oauth | `UserAuthenticator`, API authenticators |
| `SecondFactor` | totp, static pin | 2FA providers |
| `Planner` / `HostAllocator` / `PoolAllocator` | first-fit, user-dispersing, implicit dedication | deployment planners and allocators |
| `AffinityProcessor` | host affinity, anti-affinity, non-strict | affinity group processors |
| `BackupProvider` | nas, veeam, networker | backup providers |
| `KmsProvider` | database, pkcs11 | KMS plugins |
| `OutOfBandDriver` | ipmitool, redfish | OOBM drivers |
| `EventSink` | kafka, rabbitmq, webhook | event bus plugins |
| `ApiContributor` | new commands with their own response types | `PluggableService.getCommands()` |
| `Policy` hooks | quota tariffs, placement scoring, admission checks | scattered |

An extension point covers a whole area. A hypervisor driver, for example, provides discovery,
VM operations, migration, console and volume attach. Drivers declare what they support
(`Capability::LiveMigrateWithStorage`, `Capability::VmSnapshotWithMemory`, ...) instead of
the core checking the hypervisor type.

## Delivery tiers

A single trait can be implemented in three ways. The core cannot tell them apart.

| Tier | How it runs | Good for |
|---|---|---|
| **In-process** | Rust crate linked into the binary, selected by a cargo feature and enabled in config | Core drivers and anything performance-sensitive |
| **Out-of-process** | Separate process speaking a gRPC (or JSON-RPC over a Unix socket) contract generated from the trait. Any language, supervised and restarted by the server, crash-isolated | Vendor drivers, drivers in other languages, independent release cycles |
| **Script** | Executables that receive JSON on stdin and return JSON, compatible with the CloudStack 4.21+ *Extensions* framework (orchestrator and network extensions) | Quick integrations, existing CloudStack extensions |

Later there may be a fourth tier: **WASM components** (wasmtime with WIT interfaces) for
sandboxed, hot-loadable policy hooks such as placement scoring and quota tariffs.

## Rules for extensions

- An extension sees only its `spi` crate, its own configuration and storage namespace
  (`<extension>_*` tables or key/value details), and the service traits listed in its
  manifest. It never touches another context's tables.
- An extension's settings are declared like ConfigKeys (name, scope, default, dynamic or
  not). They show up in `listConfigurations` like CloudStack's own settings.
- API commands an extension contributes appear in `listApis` and are subject to roles like
  any other command.
- Extensions are versioned against the contract, not against Stapelwolk releases.

## Manifest (sketch)

```toml
[extension]
name = "storpool"
kind = "primary-storage"
contract = "primary-storage/1"
tier = "out-of-process"
command = "/usr/libexec/stapelwolk/storpool-driver"

[capabilities]
snapshots = true
volume-migration = "live"

[settings]
"storpool.api.timeout" = { scope = "storagepool", default = "30", dynamic = true }
```

## CloudStack plugin compatibility

Java plugins cannot be loaded. Existing CloudStack *Extensions* (script-based, 4.21+) should
work unchanged. Each Java plugin that Stapelwolk wants to support is ported as an extension,
and the porting status is tracked in [MODULES.md](MODULES.md).
