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
  - **Implemented purpose:** Passkey-wrapped and PIN-wrapped local app encryption identities
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/device_key_protection/protected_identity.rs`
- **HKDF-SHA256**
  - **Implemented purpose:** Passkey PRF to app identity, member signer, or app-identity wrapping key; Sentinel derivation contexts
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/device_key_protection.rs`, `nook-app/nook-platform/nook-auth2/src/auth/multi_device/sentinel.rs`
- **PBKDF2-SHA256**
  - **Implemented purpose:** Deriving the key to open an existing PIN record
  - **Primary evidence:** `nook-app/nook-platform/nook-auth2/src/auth/device_key_protection/protected_identity.rs`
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
uses the existing `protection` tag to select one payload. This excerpt
uses the module's record types and Serde imports.

```rust
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "protection", rename_all = "kebab-case")]
pub enum WrappedDeviceIdentityV1 {
    PasskeyWrappedLocal(PasskeyWrappedLocalDeviceIdentity),
    PasskeyDerived(PasskeyDerivedDeviceIdentity),
    Pin(PinWrappedDeviceIdentity),
}
```

The variant supplies `protection` exactly once. Each record type admits
only its own fields and algorithms. Check its numeric record version
separately from the outer `WrappedDeviceIdentityVersions` family tag.

| `protection` | Record version | `deviceMode` | `kdf` | `cipher` |
| --- | --- | --- | --- | --- |
| `passkey-wrapped-local` | 4 | `anti-hacker` | `hkdf-sha256` | `aes-256-gcm` |
| `passkey-derived` | 3 | Absent | `hkdf-sha256` | Absent |
| `pin` | 2 | Absent | `pbkdf2-sha256` | `aes-256-gcm` |

The Rust field `device_mode` uses `WrappedDeviceMode::AntiHacker`.
The passkey records use `PasskeyKdf::HkdfSha256`. PIN uses
`PinKdf::Pbkdf2Sha256`. Both wrapping records use
`DeviceCipher::Aes256Gcm`. A PIN record carrying `hkdf-sha256` must
fail decoding. Keep version, iteration and decoded length checks.
Successful decoding alone cannot authenticate a record.

Compare `record.protection_mode()` with `DeviceProtectionMode::Passkey`
or `DeviceProtectionMode::Pin`. Only a passkey record has a device
mode. `device_mode()` returns an error for PIN.

### Authenticated wrapping metadata

Preserve the [additional authenticated data](../../../src/auth/device_key_protection/protected_identity/cipher.rs)
byte for byte. Write the context without a prefix. Prefix every subsequent
field with its byte length. Lengths, versions and iteration counts are
four-byte big-endian integers. Call `.as_bytes()` directly on typed mode,
KDF and cipher values. Keep text as stored UTF-8 without JSON quotes.

- **PIN** starts with `nook/device-identity-pin-record/v2`, followed by
  version 2, `pbkdf2-sha256`, iterations, raw salt and raw nonce.
- **Passkey-wrapped local identity** starts with
  `nook/device-identity-passkey-wrapped-local/v1`,
  followed by version 4, `passkey-wrapped-local`, `anti-hacker`,
  `credentialId`, `userHandle`, `prfInput`, `hkdf-sha256`, `hkdfSalt`,
  `aes-256-gcm` and `nonce`. Keep the encoded strings intact.

The PRF input is metadata. Keep the PRF output, PIN, private keys and
plaintext out of these bytes. Changing a token or field order prevents
authentication of released records.

## Current protection parameters

- **Existing PIN-wrapped app identity**
  - Record version: `2`.
  - KDF: PBKDF2-SHA256.
  - Use the authenticated iteration count from the record.
  - Salt: 32 random bytes.
  - Cipher: AES-256-GCM.
  - Nonce: 12 random bytes.
  - Additional authenticated data binds the record context and parameters.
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
  - Require passkey protection for new keys and changes. A PIN can
    unlock or recover its existing wrapped key.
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

Use secret-specific types that redact formatting and wipe owned storage
on drop. For example, pass `age::secrecy::SecretString` to age scrypt.
Guard temporary plaintext with `Zeroizing<String>`,
`Zeroizing<Vec<u8>>` or a zeroizing fixed array before fallible work.
Move or borrow the guarded value. Avoid cloning, collecting or formatting
it into a second unguarded buffer.

Keep diagnostics redacted even when borrowing or dereferencing a guarded
buffer. Omit or redact `Debug` for secret-bearing fields and their
containers. Map parser and library errors to safe failures before they
can expose input, even in test diagnostics.

Logs and errors must not include:

- secret plaintext;
- private app identities;
- event-signing seeds;
- WebAuthn PRF output;
- PINs or passwords;
- vault keys; or
- unsealed provider credentials.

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
