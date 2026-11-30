# Roadmap

Each phase ends at a [compatibility level](COMPATIBILITY.md#compatibility-levels) that a test
suite proves. The phases are ordered so that Stapelwolk can run next to a real CloudStack
early, and earn trust before it writes anything.

## Phase 0: Contracts

- `xtask spec-extract`: pull the API spec (`listApis` plus response field metadata), the
  agent command catalogue, the schema snapshot and the setting catalogue from a CloudStack
  4.22 checkout and a running simulator deployment.
- Workspace skeleton, CI, dependency-rule check, licence headers.
- Conformance harness on top of cloudstack-rs.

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

- `inventory`, `agent-proto`, `agent-gateway`, `placement`, `compute`, `storage`, `images`,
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
- Schema upgrades, so that Stapelwolk can follow new CloudStack releases.
- Packaging that replaces `cloudstack-management` (same service name, paths and ports).
- Stretch: mixed Java/Stapelwolk clusters for rolling migration.
