# Nook Security Architecture

## Purpose and evidence boundary

This document explains the implemented internal security model of Nook.

It summarizes current repository evidence. It is not a claim of formal
verification, an external audit, regulatory compliance, or immunity from
vulnerabilities.

Use the linked design authorities for detailed storage and lifecycle rules.
Use [Cryptography and protected material](../../../../nook-app/nook-platform/nook-auth2/.cortex/docs/spec/cryptography.md) for
algorithm-to-purpose mappings and source anchors.

## Security objectives

Nook's implemented architecture aims to preserve these properties:

- Secret plaintext is encrypted before durable vault storage or replication.
- Vault decryption keys remain separate from encrypted provider data.
- Each authorized app has distinct encryption and event-signing identities.
- Signed event history determines authorization and rejects unauthorized or
  structurally invalid events.
- Lock clears the active vault session without deleting persisted ciphertext.
- Browser origins and extension contexts remain distinct security boundaries.
- Recovery and joining grant access through explicit cryptographic material,
  not through provider credentials.

These properties depend on correct browser, device, dependency, build, and
deployment behavior. Encryption at rest does not remove those dependencies.

## Protected assets

- **Secret plaintext**
  - Includes passwords, secure notes, cards, authenticator seeds, files, and
    provider credentials while opened.
  - Exists in an unlocked Rust/WASM session and in page-scoped presentation
    only when required by a user action.
- **Vault keys**
  - `secrets_key` encrypts secret values.
  - `members_key` protects membership catalog material.
  - Keyring-owned envelopes distribute current keys to authorized apps.
- **App encryption identity**
  - Uses a hybrid age identity (ML-KEM-768 + X25519) to open recipient envelopes.
  - The private identity is passkey-derived, passkey-wrapped or PIN-wrapped
    according to the stored protection record.
- **Event-signing identity**
  - Uses a separate Ed25519 seed and public key.
  - It signs canonical event bodies and identifies authorized actors.
- **Recovery material**
  - Includes SLIP-0039 shares, Sentinel shares, and enrollment grants.
  - Each recovery path has its own format and acceptance rules.
- **Provider credentials**
  - Replication credentials are sealed locally.
  - They authorize storage transport. They do not prove keyring membership or
    grant vault decryption by themselves.

## Trust boundaries

### Rust and WebAssembly boundary

Portable validation, cryptography, authorization, vault storage policy, and
key handling live in Rust. Web code initiates browser ceremonies and renders
public typed projections.

TypeScript and Svelte must not become alternate authorities for:

- vault-key ownership;
- actor authorization;
- cryptographic record validation;
- security-epoch rotation; or
- protected storage formats.

### Rust plaintext ownership

Give each secret a Rust owner, a purpose and a cleanup event. Keep
long-lived keys in validated, redacted types. Borrow the smallest
[typed domain value](../../dev-core/docs/architecture/typed-newtypes.md#keep-behavior-on-domain-types)
needed for an operation. Protect each owned plaintext buffer as soon
as it exists, including input awaiting validation. Cleanup must cover
success, rejection, cancellation, replacement, lock and teardown.

Trace copies through decoding, formatting, serialization and error paths.
Review `Debug`, logs, telemetry and test output separately from memory cleanup.
Ciphertext and public metadata can use ordinary buffers. Encoding a key
as hex or Base64 leaves it secret. Follow the
[Rust handling rules](../../../../nook-app/nook-platform/nook-auth2/.cortex/docs/spec/cryptography.md#record-validation-and-secret-handling)
and [browser boundaries](../../../../nook-app/nook-platform/.cortex/docs/spec/rust-wasm.md#5-vault-secrets-at-the-js-boundary).

### Static review scope

At `4004e3319`, the review scope comprised all 973 tracked Rust sources,
including tests and fuzz targets. The inventory contained 884 platform
files, 64 preflight files and 25 tool files. Two examples illustrate
why the review follows ownership through failure and drop.

- [`SymmetricKey`](../../../../nook-app/nook-platform/nook-auth2/src/wire.rs)
  redacted `Debug` but lacked cleanup on drop at that revision.
- [`WebAuthnPrfOutput`](../../../../nook-app/nook-platform/nook-auth2/src/auth/device_key_protection/webauthn_bytes.rs)
  cleared an accepted value on drop but discarded an invalid input
  vector without wiping it.

Static review cannot establish runtime erasure or account for copies in
allocators, dependencies, browsers or the operating system.

### Locked and unlocked boundary

Never write plaintext private keys, signing seeds or vault decryption
keys to a database, even temporarily. On the web and in the extension,
require WebAuthn PRF for passkey setup and unlock, protection changes,
recovery, import and restore. Stop if the required PRF result is missing.

Allow one explicit alternative when enrolling a new local app key.
A user can choose and confirm a generated device passphrase to wrap that key.
Only a stored device passphrase record, tagged `word-pin` in its V3 format,
permits subsequent passphrase unlock. Never switch an existing passkey,
retry a failed ceremony with a passphrase, or accept
the retired `pin` format. The words cannot authorize membership or
reconstruct a lost device key. Anyone with the wrapped key can test
guesses offline. See the [wrapping profile](../../../../nook-app/nook-platform/nook-auth2/.cortex/docs/spec/cryptography.md#device-passphrase).

Never use a standalone seed for signing or recovery. Leave unknown
vault rows untouched and reject them during generation migration.
The app key opens its sealed Ed25519 seed and authorized vault key
envelopes. Public keys, identifiers and protocol metadata can remain
readable. Neither a vault listing nor a cached signing public key
authorizes activation. See the
[local signer rules](../../../../nook-app/.cortex/docs/spec/devices-and-access.md#persistence-boundary).

#### Session lifetime and persisted state

Persisted IndexedDB state contains encrypted records, wrapped identities,
public metadata, and replication configuration. Unlock reconstructs an
in-memory vault session from accepted key material.

Lock clears the active session and plaintext projection. It does not erase the
encrypted vault, provider mounts, or every public identifier. See
[Vault session and lock](../../../../nook-app/nook-platform/.cortex/docs/architecture/vault-session-and-lock.md).

### Browser origin boundary

The public site, Simple Vault, Sentinel Vault, and browser extension execute in
separate origins or extension contexts. They do not share an unlocked session,
IndexedDB namespace, or WebAuthn relying-party identity merely because they
belong to the same product.

Simple Vault and the browser extension are separate apps, each with its own
app key and local protection. Simple Vault only ever uses its own app key; no app key
crosses the origin boundary. Cross-origin or extension messages use explicit,
bounded protocols.

### Replication-provider boundary

Providers store and transport encrypted event-log state. Provider credentials
are independent from vault authorization.

A provider that can read or replace stored blobs does not automatically hold
vault keys. Imported events still pass content, signature, causal, actor, and
security-epoch validation before they influence the materialized state.

### Device and authenticator boundary

WebAuthn ceremonies run in the browser and platform authenticator. Rust/WASM
accepts the bounded PRF result and credential metadata needed for the selected
protection mode.

Nook does not treat browser-reported attachment, transport, or backup metadata
as cryptographic proof. Successful app-key recovery or vault opening provides
the stronger local evidence.

## Key hierarchy and separation

1. An app owns a hybrid age encryption identity and a separate Ed25519 event
   signer.
2. A keyring owns vault key envelopes for authorized apps.
3. A vault uses separate `secrets_key` and `members_key` values.
4. Secret records are encrypted under vault key material.
5. Membership changes and security triggers update authorization history and
   may rotate the security epoch.

The following values are intentionally not interchangeable:

- provider credential and app identity;
- app encryption key and event-signing key;
- keyring and vault;
- vault identifier and vault key;
- public device metadata and verified key possession; and
- encrypted replica and trusted materialized state.

See [Keyring, app keys, passkeys, and vault keys](../../../../nook-app/nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md)
for the full ownership model.

## Encryption and integrity layers

- **Secret-value encryption**
  - Uses age scrypt recipients with a uniformly random vault key as input.
  - New records use the repository's programmatic work factor because the
    input is random key material, not a human password.
- **Per-app key distribution**
  - Uses hybrid age recipient envelopes.
- **Local app-key protection**
  - Passkey-derived mode uses WebAuthn PRF output and HKDF-SHA256.
  - The same PRF output derives the member's Ed25519 event signer under its
    own HKDF label.
  - Passkey-wrapped records use AES-256-GCM with bound
    metadata as additional authenticated data.
- **Event authenticity**
  - Uses Ed25519 signatures over canonical event bodies.
  - Uses SHA-256-derived identifiers for content and actors.
- **Keyed metadata integrity**
  - Uses HMAC-SHA256 for keyed secret fingerprints and the search catalog.

Exact versions, work factors, domain-separation contexts, and source anchors
are listed in [Cryptography and protected material](../../../../nook-app/nook-platform/nook-auth2/.cortex/docs/spec/cryptography.md).

## Authorization and event history

The encrypted event log is also the authorization history.

- Each non-genesis event is signed.
- Actor identity derives from the validated Ed25519 public key.
- Causal ancestry determines which actors were authorized before an event.
- Device revocation removes the corresponding actor from subsequent accepted
  history.
- Unauthorized actors and descendants of rejected events are quarantined.
- Security-epoch checkpoints must have the required schema, parent, trigger,
  and operation shape.
- Self-signed membership is limited to explicit join cases. Sentinel
  enrollment requires an already authorized actor.

The canonical event and epoch details remain in the development-core
[Vault event log](../../../../nook-app/nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md).

## Recovery and access paths

Nook has several implemented access paths. They do not collapse into one
generic recovery credential.

- Passkey protection derives or unwraps an app encryption identity.
- SLIP-0039 recovers encoded protected material from a threshold of mnemonic
  shares.
- Sentinel recovery reconstructs protected material from authorized encrypted
  shares and signed participant responses.
- Device join grants current vault key envelopes to an approved app.

Product behavior and user flows remain in the owning development-core specs.
Security documentation records the shared invariants and mechanisms.

## Operational and supply-chain controls

SRE owns CI, dependency policy, release, deployment, and runtime controls.
Current repository gates include dependency-policy and RustSec checks,
repository lints, Rust ecosystem checks, WASM and web verification, browser
boundary checks, and exact-head deployment verification.

Those gates reduce risk. They do not replace security review of changed trust
boundaries, cryptographic formats, authorization logic, or secret handling.

## Security change rules

A change requires security-team review when it modifies one or more of these:

- cryptographic algorithm, parameter, domain-separation value, or record
  version;
- key generation, derivation, wrapping, rotation, recovery, or destruction;
- authorization, membership, revocation, event signing, or quarantine;
- plaintext lifetime, logging, serialization, persistence, or transport;
- browser origin, extension permission, content-script, or CSP boundary; or
- provider credential sealing or replica acceptance.

The implementation stays with its functional team unless the delivery owner
assigns a bounded security expertise unit.

## Known limitations of this document

- It inventories implemented repository behavior, not every platform threat.
- It does not assert resistance to a compromised browser, operating system,
  dependency, build worker, or authorized endpoint.
- It does not define an external disclosure or incident-response program.
- It does not claim formal cryptographic review.
- Import compatibility code may use algorithms required to decrypt third-party
  export formats. Those algorithms are not automatically Nook storage choices.
