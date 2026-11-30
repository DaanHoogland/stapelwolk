// SPDX-License-Identifier: Apache-2.0

//! MySQL access over the existing CloudStack `cloud` and `cloud_usage` schemas: connection pool,
//! transactions, the schema-version gate (refuse to start on a database that is not at the
//! target release), and the ownership guard that lets a crate query only the tables it declares.
