# Cryptography and Protected Material

## Purpose

This reference maps implemented cryptographic mechanisms to their exact Nook
purpose and source evidence.

It is an inventory, not an algorithm recommendation or audit report. A crate in
a manifest is not evidence that every feature uses that crate.

## Primary mechanisms

- **Hybrid age recipient encryption (ML-KEM-768 + X25519)**
  - `age::pq::Identity` encodes a 32-byte seed as a Bech32 secret starting
    with `AGE-SECRET-KEY-PQ-1`. Its public recipient starts with `age1pq1`
    and spans 1,959 characters.
  - App and recovery members use only hybrid age keys. Nook cannot migrate
    X25519-only keys or decrypt envelopes addressed to those keys.
  - **Implemented purpose:** Per-app vault-key envelopes and enrollment material
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/multi_device/`
- **age scrypt encryption**
  - **Implemented purpose:** Vault secret records keyed by random vault material
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/crypto/vault_crypto.rs`
  - **Implemented purpose:** Keyring recovery passphrase seal over the recovery
    member's keys
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/recovery_passphrase/seal.rs`
- **AES-256-GCM**
  - **Implemented purpose:** Passkey-wrapped local app encryption identities
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/device_key_protection/protected_identity.rs`
- **HKDF-SHA256**
  - **Implemented purpose:** Passkey PRF to app identity, member signer, or app-identity wrapping key; Sentinel derivation contexts
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/device_key_protection.rs`, `nook-app/nook-platform/nook-auth2/src/auth/multi_device/sentinel.rs`
- **Ed25519**
  - **Implemented purpose:** Event signatures and actor identity
  - **Primary evidence:** `nook-app/nook-platform/nook-event-log/src/signing.rs`, `nook-app/nook-platform/nook-event-log/src/event.rs`
- **SHA-256**
  - **Implemented purpose:** Content IDs, actor IDs, public-key-derived identifiers, and bounded digests
  - **Primary evidence:**
    - `nook-app/nook-platform/nook-event-log/src/event.rs`
    - `nook-app/nook-platform/nook-event-log/src/signing.rs`
    - `nook-app/nook-platform/nook-auth2/src/auth/multi_device/state.rs`
- **HMAC-SHA256**
  - **Implemented purpose:** Vault-keyed secret fingerprints, search-catalog integrity, and SLIP-0039 share digest support
  - **Primary evidence:**
    - `nook-app/nook-platform/nook-core/src/secrets/secret_fingerprint.rs`
    - `nook-app/nook-platform/nook-core/src/vault/vault_search_catalog.rs`
    - `nook-app/nook-platform/nook-auth2/src/auth/slip39.rs`
- **SLIP-0039 threshold sharing**
  - **Implemented purpose:** Mnemonic recovery shares for protected material
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/slip39.rs`

## Wrapped device identity tags

The [protection record](../../../src/auth/device_key_protection/protected_identity.rs)
uses the existing `protection` tag to select one payload. Read V2 passkey records
into V3 without changing the passkey payload or its authenticated data.
Write V3 for new wrapped identities. Reject the retired `pin` tag.

### Passkey records

Validate the inner numeric version independently of the outer tag.

- **`passkey-wrapped-local`**
  - Use record version `4`.
  - Set `deviceMode` to `anti-hacker`.
  - Set `kdf` to `hkdf-sha256`.
  - Set `cipher` to `aes-256-gcm`.
- **`passkey-derived`**
  - Use record version `3`.
  - Omit `deviceMode`.
  - Set `kdf` to `hkdf-sha256`.
  - Omit `cipher`.

The Rust field `device_mode` uses `WrappedDeviceMode::AntiHacker`.
Both records use `PasskeyKdf::HkdfSha256`. Only the wrapped record uses
`DeviceCipher::Aes256Gcm`. Check the version and decoded lengths.
Decoding alone cannot authenticate a record.

For `record: &WrappedDeviceIdentity`, match `DeviceProtectionMode::from(record)`.

- `DeviceProtectionMode::Passkey(mode)` carries a `PasskeyDeviceProtectionMode`.
  A derived key uses `Standard`. A wrapped local key uses `AntiHacker`.
- `DeviceProtectionMode::WordPin` identifies a device passphrase.

### Device passphrase

Generate five independent uniform Orchard Street words in Rust, separate
from recovery material. This gives about 70.5 bits of entropy. Confirm
the generated sequence before wrapping. Never enroll user-chosen words.

For a device passphrase, stored under the V3 tag `word-pin`, derive the
wrapping key with scrypt using a fresh 32-byte salt, log₂ N = 18, r = 8
and p = 1. Budget 256 MiB for the scrypt work area. Never lower the cost
on failure. Use AES-256-GCM with a fresh 12-byte nonce and authenticate
the versioned protection context, KDF profile and app ID. Encode salt,
nonce and 93-byte ciphertext as unpadded base64url. Never persist the
words or derived key. After unwrapping, check the app identity against the selected keyring and validate the
sealed signer before activating the session.

### Authenticated wrapping metadata

For passkey wrapping, preserve the [additional authenticated data](../../../src/auth/device_key_protection/protected_identity/cipher.rs)
byte for byte. Write the context without a prefix. Prefix every subsequent
field with its byte length. Lengths and versions are
four-byte big-endian integers. Keep the mode, KDF and cipher typed until
the authenticated data writer encodes their labels. Preserve the stored
UTF-8 text without JSON quotes.

The passkey-wrapped local record starts with
`nook/device-identity-passkey-wrapped-local/v1`,
followed by version 4, `passkey-wrapped-local`, `anti-hacker`,
`credentialId`, `userHandle`, `prfInput`, `hkdf-sha256`, `hkdfSalt`,
`aes-256-gcm` and `nonce`. Keep the encoded strings intact.

The PRF input is metadata. Keep the PRF output, private keys and
plaintext out of these bytes. Changing a token or field order prevents
authentication of released records.

## Current protection parameters

- **Passkey-derived app identity**
  - Record version: `3`.
  - Input: 32-byte WebAuthn PRF output and bounded user handle.
  - KDF: HKDF-SHA256 with `nook/passkey-derived-age-pq/v1` as the info field.
- **Passkey-derived member signer**
  - Input: the same PRF output and user handle as the app identity.
  - KDF: HKDF-SHA256 with its own versioned domain-separation context,
    distinct from the app identity's.
  - Output: a 32-byte Ed25519 signing seed, kept in memory and sealed to the
    app key in the local keyring.
- **Passkey-wrapped local app identity**
  - Record version: `4`.
  - KDF: HKDF-SHA256 with a random 32-byte salt and
    `nook/passkey-wrapped-local-age-pq/v1` as the info field.
  - Cipher: AES-256-GCM with a 12-byte random nonce.
  - Additional authenticated data binds versioned record metadata.
- **Vault secret encryption**
  - Uses age scrypt with a uniformly random 256-bit vault key.
  - New-record programmatic work factor: `log_n = 10`.
  - Existing records retain their embedded work factor.
- **Keyring recovery passphrase seal**
  - Cipher: an age file whose only recipient is age scrypt, work factor
    `log_n = 18`, armored.
  - Passphrase: the generated words, lowercase, one space apart.
  - Plaintext: the recovery member's hybrid age identity secret and its
    32-byte Ed25519 signing seed.
  - Unsealing caps the work factor at `18`; words that do not open the seal
    fail closed with a typed error.
  - Evidence: `nook-app/nook-platform/nook-auth2/src/auth/recovery_passphrase/seal.rs`.
- **Keyring recovery passphrase words**
  - List: the vendored Orchard Street Long List, 17,576 words, pinned by
    SHA-256.
  - Generation: `getrandom` 15-bit draws with rejection sampling, so every
    word is equally likely.
  - Length: `standard` four words (about 56 bits), `high` five words (about
    70 bits).
  - Evidence: `nook-app/nook-platform/nook-auth2/src/auth/recovery_passphrase/words.rs`.

Tests may inject smaller work factors for bounded browser execution. Those test
parameters are not the production defaults.

## Key ownership

- `secrets_key`
  - Symmetric vault key for secret-value encryption.
  - Also keys privacy-preserving secret fingerprints.
- `members_key`
  - Symmetric vault key for protected membership catalog entries.
- Hybrid age app identity
  - Opens app-addressed vault-key envelopes.
  - Use passkey PRF or the [device passphrase](#device-passphrase) profile for local protection.
- App Ed25519 signing identity
  - Signs canonical event bodies.
  - Must remain distinct from the age encryption identity.
  - A passkey-derived member derives it from its passkey; other members
    keep a random installation signer.
- Provider credential key material
  - Seals replication credentials locally.
  - Does not become a vault key or membership proof.

## Record validation and secret handling

Implemented crypto records validate version, declared algorithm names, lengths,
work factors, and bound metadata before opening protected material.

- Use secret-specific types that redact formatting and wipe owned storage
  on drop. For example, pass `age::secrecy::SecretString` to age scrypt.
- Guard temporary plaintext with `Zeroizing<String>`,
  `Zeroizing<Vec<u8>>` or a zeroizing fixed array before fallible work.
- Move or borrow the guarded value. Avoid cloning, collecting or formatting
  it into a second unguarded buffer.

Keep diagnostics redacted even when borrowing or dereferencing a guarded
buffer. Omit or redact `Debug` for secret-bearing fields and their
containers. Map parser and library errors to safe failures before they
can expose input, even in test diagnostics.

Keep the following values out of logs and errors.

- Secret plaintext
- Private app identities
- Event-signing seeds
- WebAuthn PRF output
- Passwords
- Vault keys
- Unsealed provider credentials

## Import-only cryptography

Third-party import code supports the algorithms required by those export
formats. For example, encrypted Bitwarden import handles PBKDF2 or Argon2id
derivation and validates authenticated ciphertext before conversion.

Import support does not make those algorithms Nook's native vault format.

## Change discipline

When changing a mechanism or parameter:

1. Identify every persisted version and backward-compatible reader.
2. Preserve fail-closed validation for unsupported parameters.
3. Add behavior-focused Rust tests for successful and rejected records.
4. Add WASM or browser evidence only for the changed boundary.
5. Update this reference and the owning detailed architecture.
6. Route implementation through the functional team and security acceptance
   through the security team.
