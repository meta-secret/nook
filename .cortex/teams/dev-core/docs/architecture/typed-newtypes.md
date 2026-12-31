# Nook Typed Values and Lint Rollout

Generic modeling and construction rules come from Meta-Cortex Rust development.
Nook requires the following review for every Rust domain API change.

## Keep behavior on domain types

**STOP and redesign before exposing a raw value.** An urge to unwrap
a domain type is strong evidence that the caller has taken on another
type’s responsibility, violating the single responsibility principle.

1. Identify the behavior the caller needs, its owner and the invariants
   that owner protects.
2. Move the operation to the owning struct or enum. Keep representation
   fields private. Pass domain types through Rust, including private
   helpers, and return typed outcomes.
3. Reassess the design against Rust ownership, borrowing and conversion
   practices. Reviewers MUST reject raw access for caller convenience.
   Proceed with a raw representation only at a named external contract
   that cannot consume the domain type.

Rust code **MUST NOT** define or call `as_str()`, `into_inner()` or
`from_trusted()` on domain types, even at the JavaScript edge. This
overrides generic guidance permitting edge getters.

- Reject aliases, callbacks that receive raw values and equivalent
  access through `AsRef`, `Deref`, formatting or serialization.
- Validate untrusted input with `TryFrom`. Reject unchecked constructors
  and deserializers that bypass validation.

### Use From and TryFrom for conversions

**Mandatory for every authored Rust function in Nook.** Review the body of
each free function, method and associated function, including private helpers.
If it only converts one source value into another value, implement the
standard trait on the destination. Count `self` or `&self` as the source.
Check struct and enum mappings, typed projections and conversion-only
constructors regardless of their names.

- Implement `From<Source> for Target` for an infallible conversion.
  Move owned fields. For a borrowed view, implement
  `From<&'a Source> for Target<'a>` and tie the view to the source.
  Never clone, leak storage or extend a lifetime to make the conversion fit.
- Use `TryFrom<Source> for Target` with a [typed error](#typed-errors-in-rust)
  when conversion can fail. Preserve validation. Never panic or substitute
  a default to make a conversion infallible.
- Remove the old helper, including any forwarding `new`, `from_*`, `to_*`
  or `into_*` alias. Update every caller, including tests, examples and
  iterator chains. Call `Target::from` or `Target::try_from` directly.
  Use `.into()` or `.try_into()` when the context determines the target.
- Keep named operations for lookups, nontrivial calculations, policy
  decisions, effects, state transitions and builders with independent inputs.
  Preserve required trait and FFI signatures at their exact boundaries.
- Preserve wire formats, stored schemas and cryptographic checks.
  Reject conversions that broaden authority, expose raw values for
  convenience or bypass [secret ownership](../../../security/architecture/security-architecture.md#rust-plaintext-ownership).

**Owned value.** These alternative fragments use the
[vault name types](../../../../../nook-app/nook-platform/nook-core/src/vault/vault_format/model.rs)
and an owned `name: VaultNameV1`. The prohibited APIs here and below
violate the design rule even when they compile.

```rust
// Prohibited
impl VaultNameV1 {
    fn into_versioned(self) -> VaultNameVersions {
        VaultNameVersions::V1(self)
    }
}
let stored = name.into_versioned();
```

```rust
// Required
impl From<VaultNameV1> for VaultNameVersions {
    fn from(name: VaultNameV1) -> Self {
        Self::V1(name)
    }
}
let stored = VaultNameVersions::from(name);
```

**Borrowed view.** Assume an illustrative `pub struct VaultSyncBlob(String);`
and an owned `source: VaultSyncBlob`. The
[document](../../../../../nook-app/nook-platform/nook-core/src/vault/vault_format.rs)
borrows stored text. Its `detect()` operation separately checks the format.

```rust
// Prohibited
impl<'a> VaultFormatDocument<'a> {
    pub fn new(stored: &'a str) -> Self {
        Self { stored }
    }
}
impl VaultSyncBlob {
    pub fn document(&self) -> VaultFormatDocument<'_> {
        let Self(blob) = self;
        VaultFormatDocument::new(blob)
    }
}
let document = source.document();
```

```rust
// Required. The from feature of derive_more supplies From<&'a str>.
#[derive(derive_more::From)]
pub struct VaultFormatDocument<'a> {
    stored: &'a str,
}
impl<'a> From<&'a VaultSyncBlob> for VaultFormatDocument<'a> {
    fn from(VaultSyncBlob(blob): &'a VaultSyncBlob) -> Self {
        Self::from(String::as_str(blob))
    }
}
let document = VaultFormatDocument::from(&source);
```

**Fallible conversion.** The
[provider adapter](../../../../../nook-app/nook-platform/nook-core/src/errors/failure/provider.rs)
implements `TryFrom<ProviderAnswerWire> for ProviderAnswer`.
For `rows: Vec<ProviderAnswerWire>`, propagate its `ProviderAnswerMismatch`
from the enclosing operation.

```rust
// Prohibited
impl ProviderAnswerWire {
    fn into_answer(self) -> Result<ProviderAnswer, ProviderAnswerMismatch> {
        self.try_into()
    }
}
let answers = rows
    .into_iter()
    .map(ProviderAnswerWire::into_answer)
    .collect::<Result<Vec<_>, _>>()?;
```

```rust
// Required
let answers = rows
    .into_iter()
    .map(ProviderAnswer::try_from)
    .collect::<Result<Vec<_>, ProviderAnswerMismatch>>()?;
```

### Seal a key for a device

These alternative Rust fragments take untrusted public recipient text
(`raw: String`) and an owned `key: SymmetricKey`. The surrounding operation
propagates validation and sealing errors. The violations concern API
design, even when the methods compile.

**Prohibited.** The caller bypasses validation and extracts secret text.

```rust
let recipient = DevicePublicKey::from_trusted(raw);
let envelope = recipient.seal_bytes(key.as_str().as_bytes())?;
// This alternative also removes the secret from its zeroizing owner.
let secret = key.into_inner();
```

**Required.** Let the symmetric key seal itself for the typed recipient.

```rust
let recipient = DevicePublicKey::try_from(raw)?;
let envelope: AgeArmoredCiphertext = key.seal_for(&recipient)?;
```

- An already validated `age::pq::Recipient` may supply a
  `DevicePublicKey` through an infallible `From`. Derive identifiers
  from the canonical recipient text.
- A missing or invalid required key fails the operation. Never convert
  a secret to raw output. Keep secret material with its redacted,
  [zeroizing owner](../../../security/architecture/security-architecture.md#rust-plaintext-ownership)
  from input through rejection or drop.

### Encode nonsecret text at an external adapter

Use a concrete, infallible `From` only for the representation the
external consumer requires. Reject blanket conversions and any
conversion that exposes secret material. A borrowed
consumer can use `From<&'a Domain> for &'a str`. An owned string
contract can use `From<Domain> for String`, as in the
[public key adapter](../../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md#domain-values-at-the-javascript-edge).

The [browser error constructor](../../../../../nook-app/nook-platform/nook-wasm/src/failure_projection.rs)
takes `&str`. These illustrative adapter fragments assume a private
`PublicMessage(String)` holding only approved public text. The caller
owns `message: PublicMessage`.

**Prohibited.** A general getter exports the representation.

```rust
let rejection = NookRejection::new(message.as_str());
```

**Required.** Borrow the message only at the constructor call.

```rust
struct PublicMessage(String);

impl<'a> From<&'a PublicMessage> for &'a str {
    fn from(PublicMessage(text): &'a PublicMessage) -> Self {
        text
    }
}

// Inside the browser adapter:
let rejection = NookRejection::new((&message).into());
```

## Closed sets in Rust

Use an enum for each closed set of choices in all Nook Rust code.
This applies to fields, parameters, return values, comparisons and
control flow, including private code. Compare variants or match exhaustively.
Do not store or compare raw strings for these choices, even through
constants, a string newtype or a conversion back to text.

- For a discriminated payload, derive `Serialize` and `Deserialize`
  directly on the enum. Use the contract's tag, field names and variant
  spellings. Keep the payload on its variant. Never duplicate the tag
  in a field, try payload shapes in turn or dispatch with a manual codec.
- Limit each variant's fields to its legal choices. An algorithm field
  with one supported value can use a single-variant enum. See the
  [wrapped device identity example](../../../../../nook-app/nook-platform/nook-auth2/.cortex/docs/spec/cryptography.md#wrapped-device-identity-tags).
- Keep open text such as user labels and externally assigned identifiers
  in their appropriate text or validated value types. Preserve external
  protocol representations at their boundaries. Keep indispensable
  checks for duplicate keys, lengths, ranges, cross-field relationships
  and authenticity.
- Keep field-presence or scalar/null alternatives at an external
  protocol boundary only when the protocol lacks a suitable tag.
  Nook's [passkey timestamps](../../../../../nook-app/nook-platform/nook-core/src/vault/device_access/passkey_observation.rs)
  require `kind`-tagged evidence. Reject bare timestamps and null.
- Preserve released wire names, signed and authenticated bytes, and
  [numeric and boolean JavaScript contracts](../../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md#closed-choices-at-the-wasm-boundary).
  Verify those contracts independently when changing a Rust type.

## Typed errors in Rust

Use `Result<T, E>` for fallible operations throughout Nook. Define domain
errors with `thiserror::Error` in the crate that owns the operation.
This applies to private helpers, libraries, WASM, binaries, examples,
preflight, generators, tools and build scripts. A `build.rs` that derives
errors needs `thiserror` in `[build-dependencies]`. Keep infallible
operations infallible.

**Prohibited.** A catch-all message compiles but loses the distinction
between failure cases. Never classify errors by parsing display text.
Do not erase an error into `String`, `&str`, `()`, `Box<dyn Error>` or
a wrapper around one of them.

```rust
#[derive(Debug, thiserror::Error)]
enum MigrationError {
    #[error("{0}")]
    Message(String),
}
```

**Required.** Give callers a variant for each failure and retain the
typed facts they need. These two variants from
[`MigrationError`](../../../../../nook-app/nook-platform/nook-app-common/src/versioned.rs)
distinguish a source mismatch from an unsupported request.

```rust
use nook_app_common::{Migration, ObjectVersion};

#[derive(Debug, thiserror::Error)]
enum MigrationError {
    #[error("declared source {declared} differs from the decoded version {actual}")]
    SourceMismatch {
        declared: ObjectVersion,
        actual: ObjectVersion,
    },
    #[error("unsupported object migration {0:?}")]
    Unsupported(Migration),
    // Other variants omitted.
}
```

- Preserve safe causes with `#[from]` and `?`. Use `#[source]` and
  `map_err` when the caller must distinguish operations with the same
  source type. A JSON-only helper can return `serde_json::Result<T>`.
- If a cause can expose sensitive input, classify it immediately and
  discard the unsafe details. Keep them out of `Debug`, `Display`,
  source chains, browser exceptions and logs.
- Honor error types required by Rust traits and foreign interfaces at
  the adapter. Convert to the owning domain's error before propagation.
  See [WASM failures](../../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md#vault-failures).
- Only tests may use `anyhow`. Declare it under `[dev-dependencies]`.
  Propagate setup failures and assert the expected error variant.

## Inventory

### Implemented (`nook-core`)

**Identifiers and event identity**

- **`CompactToken`**
  - **Module:** `vault_ids`
  - **Wire / meaning:** 11-char base64url random suffix
- **`StoreId`**
  - **Module:** `vault_ids`
  - **Wire / meaning:** `store_{token}` vault identity
- **`SecretId`**
  - **Module:** `vault_ids`
  - **Wire / meaning:** `secret_{token}`
- **`AuthKeyId`**
  - **Module:** `vault_ids`
  - **Wire / meaning:** `key_{sha256_hex}` actor / auth row
- **`AppId`**
  - **Module:** `nook_auth2`
  - **Wire / meaning:** 16-hex installation fingerprint
- **`EventId`**
  - **Module:** `event_canonical`
  - **Wire / meaning:** `sha256u:{base64url_no_pad}` content-addressed event
- **`KeyEpoch`**
  - **Module:** `vault_epoch`
  - **Wire / meaning:** wraps `EventId` — epoch protecting payloads

**Cryptographic and wire values**

- **`Ed25519Signature`**
  - **Module:** `event_canonical`
  - **Wire / meaning:** `ed25519:{hex}` event signature
- **`Sha256Hex`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** bare 64-hex digest (content hash, checkpoint)
- **`DeviceSigningPublicKey`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** 64-hex Ed25519 verifying key bytes
- **`SymmetricKey`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** 64-hex vault symmetric key
- **`DevicePublicKey`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** Hybrid age recipient string starting with `age1pq1`
- **`DeviceIdentitySecret`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** 32-byte age seed encoded as a Bech32 identity starting with `AGE-SECRET-KEY-PQ-1`
- **`AgeArmoredCiphertext`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** age armor block

**Stored payloads and metadata**

- **`StoredRecordPayload`**
  - **Module:** `secret_types`
  - **Wire / meaning:** opaque on-disk ciphertext / JSON blob
- **`StoredVaultYaml`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** vault YAML blob
- **`SecretPayloadYaml`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** typed secret YAML before encryption
- **`IsoTimestamp`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** RFC 3339 timestamps (`created_at`, …)
- **`MemberLabel`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** human device / member label

**Event construction and connection state**

- **`VaultEventSchemaVersion`**
  - **Module:** `vault_event`
  - **Wire / meaning:** event body `schema_version`
- **`ObservedHeads`**
  - **Module:** `vault_event_builder`
  - **Wire / meaning:** validated causal head set
- **`DecryptedPlaintext`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** age-scrypt decrypt output (YAML or JSON)
- **`SigningSeedHex`**
  - **Module:** `vault_wire`
  - **Wire / meaning:** 64-hex Ed25519 signing seed
- **`VaultAccessStatus`**
  - **Module:** `vault_connect`
  - **Wire / meaning:** connect pre-flight tag (`new_vault`, `ready`, …)

### WASM / JS boundary

Keep identifiers and counts typed through Rust and WASM. Validate
incoming values in Rust before calling core. Do not duplicate validation
in TypeScript. Follow the
[JavaScript adapter rules](../../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md#domain-values-at-the-javascript-edge).

### Persisted version numbers

Use [`nook_app_common::ObjectVersion`](../../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#validating-an-object-version)
for persisted payload versions. It wraps `NonZeroU32` and serializes as
a positive integer. Keep the type in migration requests, descriptors
and errors. The family enum defines the supported versions. Store
the enum directly at roots and in child fields. Its `version` tag is
the variant name, such as `"V2"` for version 2.

Use `ObjectVersion::try_from(raw)` for a runtime `u32`. Keep the
validated version typed until serialization. Schema discriminators, protocol
tags and save counters keep their own types.

### Legitimately raw (for now)

- **`SecretValue` inner fields (`website_url`, `password`, …)**
  - **Reason:** Plaintext user content — not interchange IDs
- **`i18n` lookup keys**
  - **Reason:** Locale plumbing, not vault domain
- **`serde_json::Value` in canonical JSON**
  - **Reason:** Encoding primitive

## Domain API lint rollout

Development core owns `raw_numeric_public_api`, suppression validation, and rollout.
Both lints remain allow-by-default, so unmigrated crates remain unenforced until activated.
`nook-app-common`, `nook-i18n`, `nook-authenticator-domain`, `nook-companion-core`, `nook-companion-wasm`, `nook-wasm`, `nook-replication`, `nook-auth2`, `nook-event-log`, and `nook-core` are activated.
Later crates migrate in dependency order.
Activate a migrated crate only while the Dylint library is loaded:

```rust
#![cfg_attr(dylint_lib = "nook_domain_api", forbid(invalid_raw_numeric_api_suppression))]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(raw_numeric_public_api))]
```

Boundary exceptions use an item-scoped `expect(raw_numeric_public_api, reason = "...")`.
The reason starts with `serialization boundary:`, `database boundary:`, or `FFI boundary:` and then explains the edge.
Crate, module, type, and other blanket `allow` or expectation attributes are forbidden.
Development core owns pass/fail UI fixtures, diagnostics snapshots, and staged crate activation.
Hosted validation runs the locked standalone lint tests with the repository-pinned nightly toolchain.
The lint inspects concrete declared parameter, return, and public field types.
It also inspects generic defaults, where clauses, associated type bounds, and enclosing impl or trait predicates.
Named-trait inspection covers both local and nonlocal traits.
Reachable external reexports and inherited methods must pass before staged crate activation.

## Remaining type-safety checklist

- [ ] Raw identifier and count primitives are absent from domain and WASM
      signatures unless an external protocol owns the representation.
- [ ] Review [behavior ownership](#keep-behavior-on-domain-types) before
      accepting any raw representation, including at the JavaScript edge.
- [ ] Review [single-source conversions](#use-from-and-tryfrom-for-conversions)
      by body. Confirm every caller uses the trait and no helper alias remains.
- [ ] Constrained inputs use `TryFrom`. Only infallible conversions use `From`.
- [ ] Aggregate construction keeps independent field names visible.
- [ ] Associated constants cover only common values with stable meaning.

- [ ] `VaultEventSession` — `store_id: StoreId`, `heads: Vec<EventId>`, `key_epoch: KeyEpoch`
- [ ] `VaultProjection` maps — `BTreeMap<SecretId, …>` instead of `String` keys
- [x] `device_key_protection` — validated `DeviceKeyProtectionVersion`
- [x] `device_key_protection` — typed WebAuthn credential, user-handle, and PRF bytes
- [x] `sentinel_genesis` — validated `SentinelGenesisVersion`
- [x] `sentinel_genesis` command — typed participant count and threshold
- [x] `sentinel_unlock` — validated `SentinelUnlockVersion`
- [x] `sentinel_onboarding` — validated `SentinelOnboardingVersion`
- [x] `keyring` — `KeyringControlEpoch`
- [x] password generation — `PasswordCharacterCount` for requested length
- [x] passkey secrets — validated `PasskeySecretVersion`
- [x] passkey secrets — `PasskeySignatureCount`
- [x] seed phrases — `Bip39MnemonicWordCount` for inferred supported lengths
- [x] seed phrases — `Bip39WordSuggestionLimit` for completion result bounds
- [x] seed phrases — `Bip39WordSequenceExpectedCount` for membership checks
- [x] secret imports — typed result counts, QR batch counts, and rejected 1PUX versions
- [x] secret presentation — typed seed-word, backup-code, and attachment-byte counts
- [x] authenticator codes — validated `TotpPeriod`
- [x] authenticator codes — `TotpRemainingSeconds`
- [x] authenticator codes — `TotpUnixSeconds` for code-generation instants
- [ ] `multi_device` — `SentinelShareVersion`
- [ ] `multi_device` — `MemberEntry.enrolled_at: IsoTimestamp`, `label: Option<MemberLabel>`
- [ ] `vault_sync` — `VaultContentHash` for revision hashes
- [x] `vault_sync` — `VaultSyncUnixMilliseconds` for successful-sync timestamps
- [x] `vault diagnostics` — `VaultEncryptedPayloadCount` for event payload counts
- [x] search catalog — `SecretSearchCatalogChangeCount` for reconciliation outcomes
- [x] Core domain API activation — typed vault/sync APIs plus typed Auth2 and Event Log facade contracts
- [x] `SigningIdentity::actor_id()` → `AuthKeyId`
- [x] `access_status_for_vault_content` → `VaultAccessStatus`
- [x] `serialize_stored_*` → `StoredVaultYaml` / `StoredVaultBlob`
- [x] `sha256_hex()` → `Sha256Hex`; `VaultCrypto::decrypt_value` → `DecryptedPlaintext`
- [x] `apply_user_records_to_armored_session` → `Database`
- [x] `SigningIdentity::generate` seed → `SigningSeedHex`

## Related

- [secret-store-identity.md](../../../../../nook-app/nook-platform/nook-core/.cortex/docs/architecture/secret-store-identity.md) — `store_id` / `pk_id` rationale
- [vault-event-log.md](../../../../../nook-app/nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md) — event envelope fields
- [Rust and WebAssembly](../../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md) — WASM boundary conventions
- [dynamic-skills/testing-pyramid-and-regression.md](../../../../shared/dynamic-skills/testing-pyramid-and-regression.md) — domain testing standards
