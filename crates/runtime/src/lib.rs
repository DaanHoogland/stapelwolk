// SPDX-License-Identifier: Apache-2.0

//! Service registry and lifecycle. Binaries register implementations of the domain service
//! traits here, and the extension host loads in-process extensions and supervises out-of-process
//! ones.
