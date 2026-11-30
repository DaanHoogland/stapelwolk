// SPDX-License-Identifier: Apache-2.0

//! CloudStack-compatible cryptography: decrypting and encrypting database values in both
//! encryptor formats CloudStack writes (keyed from `/etc/cloudstack/management/key` and
//! `db.properties`), the password hash formats of the user authenticator chain, and API request
//! signature checks (HMAC, including `signatureVersion=3` with `expires`).
