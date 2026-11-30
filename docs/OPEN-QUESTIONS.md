# Open questions

Decisions still to make. When one is settled, move it to an ADR under `docs/adr/`.

1. **Target version.** *Decided:* compatibility starts at the upcoming 24.0 release; older
   versions are not supported. Until 24.0.0 is tagged, the spec follows CloudStack's `main`
   branch (`origin.snapshot` is `true`). Open: how often to refresh it before the release, and
   how to follow later releases (one spec per release, or only the latest)?
2. **Schema ownership after parity.** Stay on the CloudStack schema for good, or allow
   Stapelwolk-only tables once the switch-back guarantee is dropped?
3. **DB access.** `sqlx` with hand-written SQL (current assumption), `sea-orm`, or `diesel`?
   The `*_view` tables and the soft-delete conventions push towards plain SQL.
4. **Generated vs hand-written API types.** Generate parameter and response structs from
   `spec/api`, or write them by hand and test them against the spec?
5. **Out-of-process contract.** gRPC (`tonic`) or JSON-RPC over Unix sockets? gRPC gives
   typed contracts in many languages. JSON-RPC is easier to debug and closer to the
   script tier.
6. **WASM tier.** Worth it for policy hooks, or is out-of-process enough?
7. **Mixed clusters.** Commit to a Java/Stapelwolk mixed cluster (needs the peer protocol and
   shared job semantics), or only support a stop-and-switch migration?
8. **Async job result blobs.** `job_result` holds serialized Java response objects. Can the UI
   and clients cope if Stapelwolk writes a normalised form, or does it have to imitate the
   Java one byte for byte?
9. **Licence and home.** Apache-2.0 as an independent project, with an eye on proposing it to
   the ASF later? Check the naming against the ASF trademark policy before any public release.
10. **Crate naming.** `stapelwolk-*` for every crate, or short internal names with only the
    public crates prefixed?
