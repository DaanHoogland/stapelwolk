# spec

CloudStack contracts for the target release, extracted from a reference CloudStack (see
[docs/COMPATIBILITY.md](../docs/COMPATIBILITY.md)). Nothing here is written by hand.

| Directory | Contents | Source |
|---|---|---|
| `api/<version>/` | Commands, parameters and response fields | `listApis` and apidocs of a running reference |
| `agent/<version>/` | Agent commands and answers: Java class name, fields, types | CloudStack's `core/` module |
| `schema/<version>.sql` | Schema snapshot of `cloud` and `cloud_usage` | A freshly deployed reference database |
| `settings/<version>.json` | Setting names, scopes, defaults, dynamic flags | The `configuration` table and ConfigKey declarations |
