// SPDX-License-Identifier: Apache-2.0

//! The Stapelwolk management server. This binary only composes the other crates.

fn main() {
    println!(
        "stapelwolk-server {} (CloudStack {} compatible): nothing to serve yet",
        env!("CARGO_PKG_VERSION"),
        stapelwolk_core::TARGET_CLOUDSTACK_VERSION,
    );
}
