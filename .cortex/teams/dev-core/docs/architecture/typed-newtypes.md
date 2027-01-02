# Nook Typed Values and Lint Rollout

Generic modeling and construction rules come from Meta-Cortex Rust development.
Nook requires the following review for every Rust domain API change.

## Keep behavior on domain types

**Never extract a raw value from a domain value.** Reject every API
that exposes the representation and every use of such an API. This
rule takes precedence over conversion requirements and generic
Meta-Cortex guidance. There are no exceptions. This covers nonsecret
values, private code, tests, trait implementations and all adapters,
including storage, JavaScript, WASM and FFI.

- Keep representation fields private. Callers must never obtain the
  underlying text, bytes, number or other raw value by move, copy,
  clone or borrow. Reject field access, destructuring, casts and
  aliases that expose it.
- Reject raw outputs from `From`, `Into`, `TryFrom` and `TryInto`,
  including reverse, blanket, derived and generated implementations.
- Never define or call raw getters such as `as_str()` or `into_inner()`.
  Reject equivalent access through `AsRef`, `Borrow`, `Deref`, callbacks,
  formatting or serialization, even inside another result or container.
- Move the requested behavior to the type that protects its invariants.
  Only that type may use its private representation. Return a typed outcome
  or complete the required effect directly, such as writing a record
  in its published format. Never hand the raw value to the caller.

These test fragments compare `actual` and `expected` using this illustrative type.

```rust
#[derive(Debug, PartialEq)]
struct VaultContentHash(String);
```

Exposing the underlying string violates the rule even when the code compiles.

```rust
// Prohibited
impl From<VaultContentHash> for String {
    fn from(VaultContentHash(hash): VaultContentHash) -> Self {
        hash
    }
}
assert_eq!(String::from(actual), String::from(expected));
```

```rust
// Required. Compare the typed hashes directly.
assert_eq!(actual, expected);
```

### Use From and TryFrom for conversions

**Mandatory for every authored Rust function in Nook.** Review the body of
each free function, method and associated function, including private helpers.
First reject [raw extraction](#keep-behavior-on-domain-types).
If the function only converts one source into another permitted value,
implement the standard trait on the destination. Count `self` or `&self`
as the source.
Check struct and enum mappings, typed projections and conversion-only
constructors regardless of their names.

- Validate untrusted input at entry. Use `TryFrom` for constrained input.
  Never define or call `from_trusted()`. Reject unchecked constructors,
  deserializers and blanket conversions that bypass validation.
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
  Keep externally fixed signatures at their exact boundaries without
  exposing domain representations.
- Preserve wire formats, stored schemas and cryptographic checks.
  Reject conversions that broaden authority or bypass
  [secret ownership](../../../security/architecture/security-architecture.md#rust-plaintext-ownership).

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

**Borrowed view.** These illustrative alternatives assume an owned
`source: VaultSyncBlob`. The view borrows the typed blob for its
entire lifetime. Its private field keeps the blob's storage opaque.

```rust
// Prohibited
pub struct VaultFormatDocument<'a> {
    stored: &'a VaultSyncBlob,
}
impl VaultSyncBlob {
    pub fn document(&self) -> VaultFormatDocument<'_> {
        VaultFormatDocument { stored: self }
    }
}
let document = source.document();
```

```rust
// Required. The from feature of derive_more supplies From<&'a VaultSyncBlob>.
#[derive(derive_more::From)]
pub struct VaultFormatDocument<'a> {
    stored: &'a VaultSyncBlob,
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
- Define each known field, column or entry name once as metadata on
  the source's enum. Use the same variant for lookup, validation and
  the [typed error](#typed-errors-in-rust). Keep unknown input names
  separate. Never return the raw spelling.
  - **Prohibited.** `row.get("email").ok_or(Missing("email"))` repeats
    the spelling. The error can name the wrong column.
  - **Required.** For a `HashMap` keyed by `CsvColumn`, use
    `row.get(&column).ok_or(Missing(column))` with `column` set to
    `CsvColumn::Email`.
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

## Typed outcomes in Rust

Every meaningful computational outcome must have an explicit typed representation.
A caller may deliberately converge multiple outcomes only at the boundary that owns that decision.
Validation must produce evidence of successful admission that subsequent stages consume.

- Apply this rule throughout Nook Rust, including probes, private helpers,
  collectors, tools and tests. Use [named alternatives](#closed-sets-in-rust)
  for expected outcomes such as absence or exclusion. Propagate genuine
  failures with their [safe typed causes](#typed-errors-in-rust).
- Use [`TryFrom`](#use-from-and-tryfrom-for-conversions) for fallible conversions.
  Keep construction private to the validating owner. Require the checked
  value in later stages. Returning `()` or a flag leaves callers to
  repeat the same check on the original input.
- Never use `.ok()` or `Result::ok`. Reject equivalent erasure through
  `if let Ok`, `let Ok(...) else`, `.is_ok()`, `Err(_) => None`,
  `filter_map` or `unwrap_or_default` when they hide an outcome. At the owning
  boundary, name each case that shares a decision.

These illustrative fragments check identifier names in a static JavaScript
import. `BindingName::try_from` decodes each token or returns
`JavaScriptLiteralFailure`. Two `BindingName` values compare equal
when their decoded names match.

**Prohibited.** This can compile, but a malformed alias produces no finding.

```rust
let report = match SpecifierName::try_from(specifier).ok() {
    Some(SpecifierName::Renamed(local)) => report.flag(&local),
    _ => report,
};
```

**Required.** Only an omitted alias selects `Original`. A decoding failure
reaches the scanner before registration or reporting.

```rust
enum SpecifierName {
    Original(BindingName),
    Repeated(BindingName),
    Renamed(BindingName),
}

impl TryFrom<ImportSpecifier> for SpecifierName {
    type Error = JavaScriptLiteralFailure;

    fn try_from(specifier: ImportSpecifier) -> Result<Self, Self::Error> {
        let imported = BindingName::try_from(specifier.name)?;
        match specifier.alias {
            AliasSyntax::Omitted => Ok(Self::Original(imported)),
            AliasSyntax::Explicit(token) => {
                let local = BindingName::try_from(token)?;
                match local == imported {
                    true => Ok(Self::Repeated(local)),
                    false => Ok(Self::Renamed(local)),
                }
            }
        }
    }
}

impl RenameReport {
    #[must_use]
    fn inspect(self, name: &SpecifierName) -> Self {
        match name {
            SpecifierName::Original(_) | SpecifierName::Repeated(_) => self,
            SpecifierName::Renamed(local) => self.flag(local),
        }
    }
}

// In the scanner, register accepts only a checked &SpecifierName.
let name = SpecifierName::try_from(specifier).map_err(ScanError::StaticReference)?;
let bindings = bindings.register(&name);
let report = report.inspect(&name);
```

Test each outcome at admission. Check that omitted and repeated names
both leave the report unchanged. A renamed import must flag the local name.
Skip a runtime test only when Rust prevents the call, such as passing an
unchecked token to `register`. Keep tests for malformed input, as in
these alternative assertions.

```rust
// Prohibited. Any rejection satisfies this assertion.
assert!(SpecifierName::try_from(bad_escape).is_err());

// Required. Check the precise cause at the same boundary.
assert!(matches!(
    SpecifierName::try_from(bad_escape),
    Err(JavaScriptLiteralFailure::InvalidEscape)
));
```

## Typed errors in Rust

Use `Result<T, E>` for fallible operations throughout Nook. Define domain
errors with `thiserror::Error` in the crate that owns the operation.
This applies to private helpers, libraries, WASM, binaries, examples,
preflight, generators, tools and build scripts. A `build.rs` that derives
errors needs `thiserror` in `[build-dependencies]`. Infallible operations
such as `AppKey::generate()` must return the value directly. Never wrap
it in a `Result` that can only succeed.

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

- Preserve every safe cause in the `Error::source()` chain. Never discard
  it with `.ok()`, stringify it or replace it with context. Use `#[from]`
  with `?` for direct conversions. Use `#[source]` with `map_err` to
  distinguish operations that share a source type.
  - **Prohibited.** `reader.read().map_err(|_| ImportError::Read)?`
    can compile with a unit variant but discards the read error.
  - **Required.** For a safe `ReadError`, define `Read(#[source] ReadError)`
    and use `reader.read().map_err(ImportError::Read)?`.
- `#[error(transparent)]` delegates `source()` to the wrapped error,
  skipping that error in the chain. When callers need the immediate
  cause, use an explicit message with `#[source]` or `#[from]`.
- When input validation fails without an underlying error, report the
  precise typed reason at the boundary. Never invent a source.
- If a cause could expose sensitive input, classify it at the point of
  failure. Retain only safe typed facts. Keep sensitive details out of
  `Debug`, `Display`, source chains, JavaScript exceptions and logs.
- Honor error types required by Rust traits and foreign interfaces at
  the adapter. Convert to the owning domain's error before propagation.
  Preserve published diagnostics and wire formats.
  A JSON-only helper can return `serde_json::Result<T>`.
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

### Private representations

Keep these implementation details inside their owning operations.

- `SecretValue` stores user content such as `website_url` and `password`.
- `i18n` resolves locale lookup keys.
- Canonical JSON encoding uses `serde_json::Value`.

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
An exemption affects only this lint. It never permits [raw extraction](#keep-behavior-on-domain-types).
The reason starts with `serialization boundary:`, `database boundary:`, or `FFI boundary:` and then explains the edge.
Crate, module, type, and other blanket `allow` or expectation attributes are forbidden.
Development core owns pass/fail UI fixtures, diagnostics snapshots, and staged crate activation.
Hosted validation runs the locked standalone lint tests with the repository-pinned nightly toolchain.
The lint inspects concrete declared parameter, return, and public field types.
It also inspects generic defaults, where clauses, associated type bounds, and enclosing impl or trait predicates.
Named-trait inspection covers both local and nonlocal traits.
Reachable external reexports and inherited methods must pass before staged crate activation.

## Remaining type-safety checklist

- [ ] Reject [raw extraction](#keep-behavior-on-domain-types) in implementations
      and callers, including generated APIs and external adapters.
- [ ] Keep identifiers and counts typed through domain and WASM calls.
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
- [x] `vault_sync` — `VaultContentHash` for computed snapshot hashes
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
