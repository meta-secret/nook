# Package Responsibilities & Layers

## Overview

This document details the responsibilities, module structures, and interface boundaries of the packages under `nook-app/`.

For the high-level architecture overview and dependency DAG, see [application architecture](system.md).

---

## 1. Rust Platform Crates

Team owner: development core.

### Shared Leaf: `nook-app-common`

- **Cross-cutting primitives:** Owns dependency-light facilities needed by sibling portable crates without depending on their auth, event, or vault domains.
- **Versioned types.** Owns `ObjectVersion`, `Versioned`, `VersionFamily`
  and registry descriptors. Shared code checks explicit `.migrate()` requests.
- **Strict scope:** Authentication policy stays in `nook-auth2`, vault semantics stay in `nook-core`, and browser behavior stays in `nook-wasm` or the web packages.

### Persisted type ownership

Start with the [persisted type rules](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#rules-for-persisted-types).
Route a change by the type that owns the data.

- `nook-auth2` owns the local keyring directory, protected local key stores,
  wrapped app keys and stored record type declarations. Pass typed
  local key stores to storage. [Local key store JSON](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#reading-and-saving-a-local-key-store)
  belongs to IndexedDB I/O and generation migration.
- `nook-event-log` owns event envelopes, signed encodings and
  the evidence attached to keyring events.
- `nook-core` owns projections, device access profiles, passkey payloads,
  encrypted search buckets and browser generation rules. `nook-wasm`
  owns IndexedDB I/O, GitHub discovery checkpoints and pending records
  for genesis, keyring reconciliation and recovery cleanup.
- Ship the current payload only. Keep retired formats in the archive.
  Add a conversion only for an explicitly supported transition. Keep
  external protocol rules and current signed layouts with their owners.
- The owning crate lists supported payloads in its family enum.
  Set `VersionFamily::Current` to the payload with the highest numeric
  `VERSION`, regardless of declaration order.
  Handle every variant in `curr()`. Return the current payload
  directly and resolve its children even when the parent is current.
- Use the family enum directly for persisted roots and child fields,
  including inside collections. Derive `Serialize` and `Deserialize`
  with `#[serde(tag = "version", content = "data", deny_unknown_fields)]`.
  Keep adjacent conversions and tests beside the enum. Never add a
  version wrapper, custom Serde implementation, visitor or intermediate
  reader to select a version. Isolate supported codecs and signed bytes
  at their owning boundaries.
- Change `nook-app-common` for shared behavior. Change
  `tools/format-registry` for discovery and archive rules. The registry
  audits the Rust declarations. It never chooses runtime migrations.

### Localization: `nook-i18n`

The crate owns common messages, the translation-key trait and the runtime used by portable consumers. Each feature owns its English and Russian category messages. The Rust bundle build combines the declared feature fragments and preserves their dotted key paths. The Rust code generator derives browser bindings from those same inputs.

### Authenticator Domain: `nook-authenticator-domain`

- **Portable closed values:** Owns passkey-protection values, TOTP metadata, and backup-code update policy shared across authentication, vault, and extension boundaries.
- **Dependency-light boundary:** Has no dependency on another Nook crate.
- **Strict scope:** Browser ceremonies, persistence, extension lifecycle, and presentation remain in consumers and adapters.

### Keyring and Authorization: `nook-auth2`

- **Keyring and app-key foundations:** `KeyringId`, keyring control records, app keys (`AppKey` / `AppId`), passkey bindings, and keyring-owned per-vault DEK envelopes belong here. Keep `device_id` only where the wire format requires that field.
- **App-key protection:** Passkey PRF validation plus HKDF/AES-GCM wrapping for an installation-specific private app key. Browser/WebAuthn ceremonies stay outside this crate. Support both wrapped local and deterministic passkey-derived app keys.
- **Authorization envelopes:** The keyring control log owns DEK envelopes. Never infer membership from cached `auth:` rows. Vault creation requires a keyring with at least one key and a generated DEK.
- **Quorum recovery:** Fixed-policy SLIP-0039 recovery roots, protected per-device shares, and recovery-envelope helpers for `secrets_key` and `members_key` live here. Recovery exchange state stays out of sync providers.
- **Key material and row types:** Portable newtypes for vault key material, auth/member ids, age-armored ciphertext, signing public keys, and the opaque `StoredSecretRecord` row shape shared by user secrets and auth metadata.
- **No provider I/O:** No GitHub, Drive, iCloud, IndexedDB, OAuth, PAT, browser APIs, or sync reconciliation. Provider credentials authorize replica access only; they are not keyring-membership or vault-unlock credentials.
- **Portability:** Compiles on native and `wasm32-unknown-unknown` so browser, extension, CLI, server, mobile, HSM, YubiKey, and future quorum-recovery adapters share identical key-access semantics.

### Replication Mechanics: `nook-replication`

- **Causal index:** Generic parent relationships, heads, ancestry, concurrency, pending-parent handling, deterministic topological ordering, quarantine indexing/exclusion, and set union.
- **Replica bookkeeping:** Provider-neutral immutable event bytes, per-provider outboxes, and missing-event repair planning.
- **No keyring or vault policy:** No keyring membership, vault operation, secret payload, actor authorization, key epoch, projection, provider credential, or session behavior. It supplies mechanics independently to keyring-control and vault-event-log callers.
- **No provider I/O:** No GitHub, Drive, iCloud, IndexedDB, OAuth, browser API, or network transport. Hosts load and persist raw bytes.
- **Portability:** Compiles on native and `wasm32-unknown-unknown` without dependencies on `nook-core`, `nook-wasm`, or `nook-web`.

### Signed Vault History: `nook-event-log`

- **Canonical envelope:** Content-addressed event ids, canonical JSON body encoding, Ed25519 signatures, schema validation, and stable YAML storage bytes.
- **Vault operations:** Encrypted secret mutations, membership events, epoch checkpoints, and opaque fingerprint metadata.
- **Authorization graph:** Vault actor authorization layered over `nook-replication` generic causal index, including pending and quarantined events.
- **Projection:** Deterministic encrypted vault projection, replacement and security conflicts, key-epoch metadata, and replay-invariance checks.
- **Event-store orchestration:** Typed append, union, store classification, and compatibility between opaque replica bytes and validated vault events.
- **No plaintext or provider I/O:** No plaintext secret models, key encryption, GitHub, Drive, iCloud, IndexedDB, OAuth, browser APIs, or network transport.
- **Portability.** Uses `nook-app-common` for typed migrations,
  `nook-auth2` for wire and key-access types and `nook-replication`
  for causal ordering. It has no dependency on `nook-core`, `nook-wasm`
  or `nook-web`.

### Extension Companion Domain: `nook-companion-core`

- **Portable extension policy:** Owns authentication workflow, pairing records, host classification, and form-field classification.
- **Shared domain inputs:** Depends on `nook-authenticator-domain`, `nook-event-log`, and the `nook-i18n` translation keys without importing browser APIs.
- **Strict scope:** Chrome lifecycle, DOM observation, WASM adaptation, and presentation stay outside this crate.

### Application Domain Core: `nook-core`

- **`src/auth/`:** Compatibility re-exports for `nook-auth2` plus the core-only adapter that replays vault event operations into auth metadata state.
- **`src/crypto/`:** Vault encryption and key-epoch re-encryption. Canonical event signing lives in `nook-event-log`.
- **`src/secrets/`:** Secret payload types/views, mnemonic helpers, password generation, and plaintext session mutation helpers.
- **`src/sync/`:** Storage-provider validation/configuration, credential sealing, provider snapshot decoding, vault reconciliation, and portable sync workflow states.
- **`src/sync/s3_protocol/`:** The S3 provider protocol without I/O: object keys, SigV4 signing, request building, listing parsing, and answer classification.
- **`src/vault/`:** In-memory database, vault formats, import/connect, event-session application services, session-cache workflows, typed access states, and portable idle/sync runtime policy. Signed history delegates to `nook-event-log`.
- **Application services:**
  - `vault_connect`: provider-agnostic connect decisions.
  - `vault_session` / `vault_session_cache`: unlock and session hydration.
  - `auth/enrollment`: keyring enrollment.
  - `nook-event-log::builder` / `vault_event_session`: mutation and event orchestration.
  - `vault_sync_session` / `vault_sync_store`: sync reconciliation.
- **Host boundary:** `LocalEventStore` and `MemoryVaultStore` are portable in-memory service inputs. Browser event storage, projection cache, clocks, secure randomness ceremonies, and provider transports remain adapters in `nook-wasm`. S3 is split at this boundary: `nook-core` owns the protocol, and `nook-wasm` only sends its requests.
- **Root exports:** `nook-core` keeps established `nook_core::...` type and function paths available and re-exports the event-log domain alongside core-owned application services.

---

## 2. WebAssembly Bridge Layer

Team owner: development core for typed provider contracts. Web development
owns consumer adapters after generated bindings.

These crates and their generated consumer bindings are routed through
`internal_api_expert`. No separate WASM or bridge expert exists.

### Companion Bridge: `nook-companion-wasm`

- **Size-sensitive bridge:** Exposes `nook-companion-core` policy to extension contexts through `wasm-bindgen`.
- **Generated binding boundary:** Generated TypeScript and WASM artifacts live under `nook-web-shared/src/extension/nook-companion-wasm`.
- **No duplicated policy:** Authentication, pairing, host, and form-field rules remain in `nook-companion-core`.

### Bridge: `nook-wasm`

- **`NookVaultManager`:** Manages WASM session state including typed `Database`, vault metadata, `secrets_key`, `members_key`, `VaultCrypto`, device identity, and GitHub SHA.
- **Storage I/O:** Manages IndexedDB (`rexie`) and GitHub REST API (`reqwest`) network and database calls. It also executes the S3 requests that `nook-core` builds.
- **Device protection:** Persists protected identities, builds WebAuthn PRF option payloads via `1Password/passkey-rs` `passkey-types`, and exposes typed setup/unlock values to the web layer.
- **Exported methods:** Exposes `connect`, `add_secret`, `approve_join_request`, and search query APIs.
- **No domain logic in WASM:** Validation, crypto, format conversions, and session decisions delegate directly to `nook-core`.
- **Runtime wrappers:** Runtime policy, secret forms, diagnostics, and Sentinel session state are core-owned values exposed through typed wrappers.

---

## 3. Web Presentation Packages

Team owner: web development.

### `nook-vault-simple`

- **Simple Vault product boundary:** Provides fixed Simple capability, Simple-only local registry, create/import/open/manage flows, and the extension-consent pairing route.
- **Origin isolation:** Deploys to `simple.nokey.sh` with its own origin-scoped IndexedDB, WebAuthn RP ID, session state, security headers, and Cloudflare Pages project. The same production build is also served at `simple.meta-secret.io`, a separate browser origin with its own storage, RP ID, and session state.

### `nook-vault-sentinel`

- **Sentinel Vault product boundary:** Provides fixed Sentinel capability, Sentinel-only local registry, genesis/quorum/import/open/manage flows, no extension route or protocol UI, and Rust-rejected extension approval.
- **Origin isolation:** Deploys to `sentinel.nokey.sh` with independent origin storage and security headers.

### `nook-web-app`

- **Public site and test harness:** Public `nokey.sh` landing page, marketing/docs routes, and unified local/e2e test harness. Production build contains no active vault entrypoint.

### `nook-web-shared`

- **Source-only shared package:** Provides TypeScript helpers and Svelte 5 presentation primitives shared by Simple, Sentinel, and the browser extension.
- **Module organization:** Browser-owned modules are grouped by capability (`app`, `auth`, `content`, `enrollment`, `extension`, `runtime`, `vault`). Presentation components live in feature-oriented subpackages.
- **Single generated WASM binding:** `nook-wasm` compiles once into `nook-web-shared/src/vault-app/lib/nook-wasm`. Applications configure distinct immutable Rust identities during initialization.

### `nook-web-extension`

- **Manifest V3 companion:** Browser extension source in `nook-app/nook-web/nook-web-extension/src` and build output in `dist/`.
- **Simple Vault pairing:** Each build pairs with exactly one Simple vault via the extension device-protection widget and consent route. `NOOK_EXTENSION_VAULT` (`task extension:build VAULT=<name|url>`) selects it: `nokey` (default, `simple.nokey.sh`), `meta-secret` (`simple.meta-secret.io`), `localhost`, or an absolute Simple vault URL. Companion WASM owns the names, and an unknown name fails the build. The `meta-secret` package has its own extension identity and installs beside the `nokey` one; Rust's `KnownSimpleVault` decides which targets get one. It ships in the Simple artifact's `downloads/`, and the Simple vault offers the package for its own host. Every known Nook vault origin is excluded from content script injection.
- **Domain delegation:** TypeScript coordinates Chrome APIs, DOM inspection, WebAuthn ceremonies, and timers, while delegating portable policy, payload validation, and persistence decisions to Rust/WASM.

### `nook-web-research`

- **Disposable UI experiment catalog:** Svelte 5 + Vite catalog for isolated UI experiments under `src/experiments/`. Has no production coupling, WASM dependency, or build pipeline ties.
- **Expert-routing exclusion:** This package is non-production and receives no module expert.
