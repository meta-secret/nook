# Reference: Rust + WebAssembly (wasm-bindgen)

## 1. Wasm Bindgen Setup

- Use `wasm-bindgen = "0.2.130"` as declared in
  `nook-app/nook-platform/nook-wasm/Cargo.toml`.
- Export functions with `#[wasm_bindgen]`. Domain logic stays in `nook-core`; WASM wraps I/O and session state.
- Keep exported function and method names unchanged. Do not add callable
  `js_name` overrides. Generated TypeScript calls the authored Rust name, even
  when that means `snake_case`. Property accessors and imported JavaScript APIs
  may still use `js_name` for the external property or API they represent.
- Examples: `connect`, `add_secret`, `filter_secrets`, `generate_password`.

## 2. Compiling for the web

- `task wasm:build` invokes wasm-pack from the **Rust workspace root**
  (`nook-app/nook-platform`) for two packages:
  - the featureless `nook-wasm` vault bridge (Unified/Simple/Sentinel/extension
    background); and
  - tiny `nook-companion-wasm` (content-script heuristics + host policy).
- Both packages target `wasm32-unknown-unknown` with fixed-width SIMD
  (`simd128`). The browser or test runtime must support this WebAssembly feature.
- Realm enforcement stays in Rust-owned application configuration for the vault
  package.

**Build mode**

- `WASM_BUILD_MODE` defaults to `dev`.
- Dev mode runs release `wasm-pack` with `--no-opt` and stamps
  `.wasm-source-sha256` with `no-opt`.
- `WASM_BUILD_MODE=prod` runs the Binaryen size-focused `wasm-opt -Oz` pass and
  stamps `optimized`.
- Local `task check`, `task setup`, `task web:dev`, `task wasm:build`, PR CI,
  and main development delivery use dev mode.
- Release CI passes `WASM_BUILD_MODE=prod`.

**Fast local iteration**

- `task wasm:build:fast` regenerates the web pkg on the mounted worktree in
  dev/no-opt mode.
- It uses the existing `nook-web:local` image and bind-mounts the worktree.
- Run `task setup` once first if that image does not exist.
- `task wasm:build:prod` is the explicit optimized local path.

Production vault HTML preloads the fingerprinted `nook-wasm` artifact so the
browser can fetch it while JavaScript loads. The isolation verifier reports raw
and Brotli-compressed WASM sizes and enforces the release ceilings. Simple and
Sentinel share that artifact; they do not load `nook-companion-wasm` during
universal vault startup.

- **CI:** PR and main call Task with `WASM_BUILD_MODE=dev` to skip `wasm-opt`.
  - Release alone uses `WASM_BUILD_MODE=prod` so stable artifacts are optimized
    exactly once.
- **Default tests:** PR/main runs `task wasm:test`.
  - Execute wasm-bindgen tests in Node through
    `wasm-pack test --node --release nook-wasm`.
  - Keep Node tests in release mode to reuse the release dependency lineage.
  - Compile that release test graph as a sibling of `wasm-pack build`.
  - Do not rebuild workspace crates at the Node-test join after the lib-only
    export path.
- **Browser tests:** Gate IndexedDB tests behind `browser-wasm-tests` and run
  them manually with `task wasm:test:browser`.

**Rust quality capabilities**

The feature-to-main slow validation stage supplements Clippy, unit tests, and
coverage with:

- cargo-deny and RustSec dependency policy;
- Proptest generated invariants;
- Insta snapshots;
- Loom concurrency permutations;
- cargo-fuzz parser campaigns;
- Kani bounded proofs; and
- pinned Dylint libraries.

See [quality.md](../../../../../.cortex/teams/sre/workflows/quality.md#quality-and-release) for the
current selection rules and cost tiers.

- **Toolchain:** Install `wasm-pack` in Docker through the
  [official init script](https://wasm-bindgen.github.io/wasm-pack/installer/)
  pinned with `VERSION`.
  - Let `wasm-pack build` install the matching `wasm-bindgen-cli`; do not use
    `cargo install`.
- **Binaryen:** Bake `wasm-opt` into the base image with pinned
  `BINARYEN_VERSION` under `/usr/local/bin`.
  - Run post-link optimization with that local binary.
  - Never download it at build time.
  - Use a modern version because old Debian Binaryen corrupts `externref` tables.

## 3. Session state (`NookVaultManager`)

- `meta.secrets` — per-key armored ciphertext for the unlocked vault; the
  manager does not retain a hydrated plaintext `Database`
- `crypto` — `nook_core::VaultCrypto` (derived once per connect)
- `query_secret_page_js` — briefly decrypts only the requested page (maximum 100
  records; the web app uses 50), zeroizes each full record, and returns a typed
  metadata-only `NookSecretPage`
- `decrypt_secret_js` — decrypts exactly one full `NookSecretRecord` for an explicit
  reveal or secret-value copy
- encrypted search catalog — decrypts authenticated ID-derived buckets once per
  unlocked session, then scans normalized metadata in WASM memory
- GitHub/IndexedDB I/O via `reqwest` / `rexie` — not in `nook-core`

## 3a. Browser API boundaries

- Prefer Rust wrapper crates over direct Web APIs in `nook-wasm`: use
  `gloo-storage` for `sessionStorage`/`localStorage`, `gloo-file` for browser
  file reads, `rexie` for IndexedDB, and `reqwest` for provider HTTP calls.
- Avoid direct `web-sys`/`js-sys` in normal WASM code. If no wrapper exists for
  a narrow browser API, isolate the direct call in the smallest adapter module
  and keep it out of domain/session policy.
- Browser lifecycle glue belongs in TypeScript/Svelte: DOM event listeners,
  timers, Vite `import.meta.env` parsing, viewport/URL state, and UI callbacks.
  The closer a behavior is to `document`, `window`, or rendering lifecycle, the
  more strongly it belongs in `nook-web`.
- `nook-wasm` may own durable browser storage/provider adapters and typed
  manager state; `nook-web` owns presentation and browser orchestration.

### Closed choices at the WASM boundary

Apply the [Rust closed-set rule](../../../../../.cortex/teams/dev-core/docs/architecture/typed-newtypes.md#closed-sets-in-rust)
to storage, adapters and application logic. Use typed enums in calls and
comparisons. For discriminated records, derive Serde on the enum and
use the existing wire tag directly. Keep valid algorithms and modes
specific to each variant.

Preserve generated JavaScript enum names and numeric discriminants.
When a published protocol uses a primitive, derive Serde with the
existing conversions so JavaScript keeps the same values.

- [`AuthenticationOutcomeVerdict`](../../../nook-companion-core/src/outcome_evidence.rs)
  uses `#[serde(try_from = "u32", into = "u32")]`. Reject unknown
  numbers at conversion.
- [`PageLoginContext`](../../../nook-companion-core/src/page_field_classification/route_evidence.rs)
  uses `#[serde(from = "bool", into = "bool")]`. JavaScript still
  receives a boolean.

Keep field-presence or scalar/null alternatives only for external
protocols without a suitable tag. Isolate required protocol checks at
the boundary.

### Persisted data at the browser boundary

Apply the [persisted type rules](../../../nook-core/.cortex/docs/architecture/vault-schema-versioning.md#rules-for-persisted-types)
before exposing a durable type through WASM. Use each family enum
directly at the storage root and in child fields. Derive `Serialize`
and `Deserialize` with
`#[serde(tag = "version", content = "data", deny_unknown_fields)]`.
Validate the map shape at the boundary. Accept either key order.
Never add version wrappers, hand-written Serde implementations,
visitors or intermediate readers for version selection.

- **Version selection.** Set `Current` to the payload with the highest
  numeric `VERSION` regardless of variant order. The registry verifies
  this choice and checks that `From` conversions link adjacent payloads.
  Rust checks the conversion types. Never select a storage version in
  JavaScript.
- **Resolution.** Use `From` or `Into` directly in the family’s `advance()`
  for one step and in `curr()` for all steps to the current payload.
  Resolve children even when the parent is current. `family.version()`
  returns the payload's `ObjectVersion` directly. Both `version()` and
  `curr()` are infallible.
- **Error handling.** Reject invalid input when decoding and invalid
  requests when calling `.migrate()`. Keep `ObjectVersion` in migration
  requests and errors.

Accept only the current internal contract. Reject retired shapes,
missing required ID prefixes and absent required fields without aliases,
inferred values or cleanup writes. Keep genuinely optional fields in the
current contract. Scope external names and defaults to their protocol
or import adapter. An archived schema never enables a reader.

## 4. Typed WASM boundary (`nook-app/nook-platform/nook-wasm/src/types.rs`)

Follow the [keyring vocabulary](../architecture/keyring-vault-architecture.md#normative-vocabulary)
in Rust types, modules, files, WASM exports, TypeScript and Svelte. Use
`KeyringId`, `keyring_id` and `keyringId` for the same value. Keep `Keyring`,
`KeyringDirectoryV1` and `LocalKeyStoreV2` distinct. Do not add aliases.
Preserve signed bytes, storage keys and published fields with explicit
Serde names at their boundaries. Keep device identities, OAuth account
identities and `IdentityDocument` distinct from keyrings.

**Use Rust-derived ABI types instead of authored raw `JsValue` for application
data shapes.** Use `#[wasm_bindgen]` classes for object-owned boundaries. Use
`Tsify` with `from_wasm_abi` when the declared ABI is a structural DTO.
Browser adapters use the narrowest typed `web-sys` /
`js-sys` object supported by the external API.

### Vault failures

The [vault bridge](../../../nook-wasm/src/failure_projection.rs) converts a
Rust `NookError` into a `NookRejection`. JavaScript receives a native
`Error` named `NookFailure`. Its `cause` carries the typed failure.
Display text carries no application decisions.

Keep [domain errors](../../../../../.cortex/teams/dev-core/docs/architecture/typed-newtypes.md#typed-errors-in-rust)
inside Rust. Restrict foreign error values to the adapter that receives
or returns them. For example, an IndexedDB binding can catch a JavaScript
exception. Classify it by operation before returning to domain code.
Never copy exception text, rejected input or a Rust source chain into
the browser's `cause`.

- `read_nook_failure` decodes a Nook error’s cause. A missing or malformed
  cause yields an explicit decoding failure.
  - For other errors, Rust first recognizes `WebAssembly.RuntimeError`
    as an engine trap. It then checks for wasm-bindgen’s fixed message
    that indicates the engine is busy.
  - Remaining errors contribute only their foreign error class.
    No raw exception text enters the failure.
- `failure_report` takes the failure and the operation’s catalog key.
  Rust checks the key against the catalog. The report retains the
  original `operation` and `failure` alongside the selected `messageKey`.
- `failure_ends_invite` checks the primary cause. An expired or redeemed
  invite requires a new link. A failure restoring the previous provider
  cannot change that decision.

The generated bindings and their consumers change together. The failure
type changes the in-process API. The encrypted invite format, provider
snapshots and vault records keep their existing schemas. No stored data
needs migration.

### Required actions

- Keep domain identifiers and counts wrapped at the WASM boundary.
- Review every conversion under
  [domain values at the JavaScript edge](#domain-values-at-the-javascript-edge).
- Export a canonical fieldless core enum directly through `wasm_bindgen`.
- Wrap data-carrying core enums in generated WASM objects when direct export is
  unavailable.
- When an ABI parameter is a `#[wasm_bindgen]` class, make JavaScript construct
  it through generated constructors or static factories.
- When `Tsify` with `from_wasm_abi` declares a structural DTO parameter, accept
  the generated structural object with its exact fields.

### Prohibited actions

- Do not create a mirrored bridge enum or translate variants manually.
- Do not accept a plain object, string tag, or raw discriminant in place of a
  declared `#[wasm_bindgen]` class.
- Do not introduce a WASM class merely to replace a generated structural DTO.

Syntax-aware repository preflight rejects authored `JsValue` paths before
wasm-bindgen macro expansion. Clippy's built-in `disallowed_types` cannot
distinguish wasm-bindgen's generated ABI code from authored code.

- **`NookSecretListItem`**
  - **Use:** Metadata-only list item with no credential/body getters
- **`NookSecretRecord`**
  - **Use:** One explicitly decrypted vault item; freed on hide/action completion
- **`NookSecretPage`**
  - **Use:** Page-scoped metadata items plus total/offset/limit
- **`NookJoinRequest`**
  - **Use:** Pending device join rows (`deviceId`, `publicKey`, `requestedAt`)
- **`NookVaultMember`**
  - **Use:** Enrolled devices (`authId`, `deviceId`, …)
- **`NookVaultSyncResult`**
  - **Use:** `sync_vault_from_storage` payload (`changed`, `accessStatus`, `secrets`, `pendingJoins`, `vaultMembers`)
- **`NookVaultClientPolicy`**
  - **Use:** Portable login, lock, sync, join, vault-switch, and pagination decisions
- **`NookSecretFormFields`**
  - **Use:** WASM wrapper over core-owned variant-specific `SecretFormFields`; static constructors select the variant

- **Rust decisions:** Provider scoping, locked-device visibility, staged connect
  arguments, remote-reference normalization, and sync metadata updates cross as
  Rust-owned functions over typed provider rows.
- **Svelte adapter:** It may clone reactive values into plain boundary inputs.
  It must not reproduce decisions.
- **Web imports:** Import generated types from `./nook-wasm/nook_wasm`, or
  re-export through `nook.ts`.
  - Do not add TypeScript mappers that rebuild plain objects from WASM output.
- **Generated wrapper ownership:** A wasm-bindgen class passed by value is
  consumed when `__destroy_into_raw()` clears its JavaScript pointer.
  - Do not call `.free()` afterward, including in promise `finally`.
  - That throws `null pointer passed to rust` and can reject an otherwise
    successful async Rust operation.
  - Continue freeing wrappers returned to JavaScript after copying out data.
  - A wrapper passed by reference remains owned by JavaScript.
  - Free that wrapper exactly once after its final use.

## 5. Vault secrets at the JS boundary

Keep [plaintext ownership](../../../../../.cortex/teams/security/architecture/security-architecture.md#rust-plaintext-ownership)
in Rust. A browser or file format may require a raw string or byte array
for an explicit reveal, edit, copy, fill, submission, import or export.
Expose only the required value at that boundary. Guard incoming Rust
buffers before parsing and release browser references on completion,
failure, cancellation, replacement, lock or teardown. Clearing a JavaScript
reference cannot guarantee erasure. Never keep a plaintext mirror or
return secrets through error messages.

- **Stored record type.** [`nook-auth2`](../../../nook-auth2/src/records.rs)
  owns `SecretType` and the opaque stored row. [`nook-core`](../../../nook-core/src/secrets/secret_types.rs)
  re-exports the type and owns payload structs, `SecretValue` and `SecretRecord`.
- **Typed values.** Use enums for closed choices and domain newtypes
  for identifiers and counts.

Primary modules:

- `vault_wire.rs` — crypto/wire blobs
- `vault_ids.rs` — prefixed ids
- `event_canonical.rs` — `EventId`, `Ed25519Signature`
- `vault_event.rs` — event envelope + `VaultEventSchemaVersion`

- **Inventory and versions:** Follow
  [typed newtypes](../../../../../.cortex/teams/dev-core/docs/architecture/typed-newtypes.md).

### Domain values at the JavaScript edge

**STOP and redesign before exposing a raw value.** A request to unwrap
a domain type is strong evidence of misplaced responsibility under the
single responsibility principle. The
[Rust domain API review](../../../../../.cortex/teams/dev-core/docs/architecture/typed-newtypes.md#keep-behavior-on-domain-types)
is mandatory for every adapter.

1. Identify the behavior, its owner and the invariants it protects.
2. Move the operation to the owning struct or enum. Keep representation
   fields private. Pass domain inputs through Rust and return typed
   outcomes.
3. Reassess the design against Rust ownership and borrowing practices.
   Reviewers MUST reject raw output for caller convenience. Only a
   named, unavoidable external contract can require a raw representation.

Even at the JavaScript edge, Rust code **MUST NOT** define or call
`as_str()`, `into_inner()` or `from_trusted()` on domain types.
Reject aliases, raw callbacks, `AsRef`, `Deref`, formatting or
serialization used to bypass this rule. Never convert a `SymmetricKey`
or another secret key to raw output. Keep its zeroizing Rust owner.

These Rust fragments show independent input and output adapter calls.
Assume `raw: String` from the host and an owned `join: JoinRequest`.
The input operation propagates validation errors. The published
[`NookJoinRequest.publicKey`](../../../nook-wasm/src/types/access.rs)
property requires a nonsecret string.

**Prohibited.** These calls violate the API rule even if they compile.

```rust
let recipient = DevicePublicKey::from_trusted(raw);
let public_key = join.public_key.as_str().to_owned();
// Consuming the field through a raw getter also violates the rule.
let public_key = join.public_key.into_inner();
```

**Required.** Validate untrusted input through `TryFrom`. Reject
unchecked constructors and blanket conversions. Use the infallible
`From<DevicePublicKey> for String` only to encode the public field
for JavaScript. Preserve the wire format.

```rust
let recipient = DevicePublicKey::try_from(raw)?;
// At the publicKey output boundary:
let public_key = String::from(join.public_key);
```

### User-facing messages and secret records

When a core policy enum selects a user-facing message:

- keep the exhaustive enum-to-translation-key mapping beside that enum in
  `nook-core`;
- a typed WASM adapter may translate the selected key from the active catalog
  and return the render-ready message; and
- TypeScript/Svelte supplies reactive locale/catalog state and renders the
  result.

- **Domain enum mapping:** TypeScript/Svelte must not repeat the switch.
  - Apply this test to every web facade, not only large helpers.
- **Portable policy:** Predicates, normalization, parsing, ordering, fallback
  selection, pagination, interpolation, and derived DTO fields belong in
  `nook-core`.
  - `nook-wasm` exposes the typed result.
- **Permitted web switch:** Keep a switch over a Rust decision only when its
  branches apply Svelte state or invoke browser lifecycle operations.
  - Data, label, key, or message selection belongs in Rust.
- **Web adapter inputs:** Browser time/API acquisition and conversion of Svelte
  proxies into plain typed values remain web responsibilities.
  - Arithmetic and policy over those values remain Rust responsibilities.
- **Long-running phase:** Expose the canonical phase as a Rust-owned
  `#[wasm_bindgen]` enum.
  - Keep loading, submitting, and browser-ceremony activity as host-only
    request flags.
  - Do not add transient UI states to the domain phase or mirror it with a
    TypeScript string union.

**Do not duplicate in TypeScript.** List/search UI consumes
`NookSecretListItem`; it cannot access password, API key, seed words, login
notes, or secure-note bodies. Explicit reveal/copy calls return one
`NookSecretRecord`, which must be freed as soon as the action or revealed state
ends.

- **`nook-core`**
  - **Responsibility:** Schema, validation, YAML parse/serialize, display/search helpers (`secret_view.rs`)
- **`nook-wasm`**
  - **Responsibility:** Typed boundary structs, `build_secret_yaml`, session CRUD
- **`nook-web`**
  - **Responsibility:** Svelte forms and rendering; the type picker uses Rust-owned generated `SecretType` values

**Reads:** page queries convert decrypted records into
`Vec<NookSecretListItem>` and zeroize the full records before returning.
`decrypt_secret_js(id)` is the only list-flow path that creates a full
`NookSecretRecord` in JavaScript.

**Writes:** Forms construct `NookSecretFormFields`, call `build_secret_yaml(fields)`
(Rust validation), then `add_secret` / `replace_secret`. New item ids use
`NookVaultManager.generate_secret_id()`.

**Mobile / other hosts:** Link `nook-core` directly (UniFFI, JNI, etc.) and reuse the same `SecretRecord`, `SecretValue`, and `secret_view` helpers — no TS mirror required.

### Adding a new secret type

1. Change the `SecretType` family in `nook-auth2`. Preserve existing
   signed record encodings. Add the payload and `SecretValue` conversion
   arms in `nook-core/src/secrets/secret_types.rs`.
2. In `nook-core/src/secrets/secret_view.rs`, extend the form conversion
   used by `SecretPayloadYaml::try_from(&fields)`. Update `display_title`,
   `group_key`, `summary`, and `matches_search` in
   `secret_view/secret_record_presentation.rs`.
3. **`nook-app/nook-platform/nook-wasm/src/secret_api/secret_record.rs`** — add typed getters on `NookSecretRecord` for the new fields.
4. **`nook-app/nook-platform/nook-core` tests** — round-trip and validation tests (authority for payload behavior).
5. **`nook-app/nook-web`** — add-secret form fields + `SecretDetailRow` rendering only. **No** new TS struct mirror or `parseVaultItem` arm.
6. **Playwright** — e2e for the new form if user-visible.

## 6. Testing

- Test vault formats, crypto, validation, and passwords in `nook-core`.
- Keep domain policy failures authoritative in focused core tests.
- **Generated-package ABI changes**
  - **Required actions**
    - Test an introduced or changed generated-package ABI from JavaScript or
      TypeScript.
    - Place and wire the test into the relevant existing consumer test and CI
      path.
    - Import the generated package built for that consumer path.
    - Construct exported WASM classes through their generated API when a
      parameter is declared as a `#[wasm_bindgen]` class.
    - Construct generated structural DTO objects when a parameter is declared
      through `Tsify` with `from_wasm_abi`.
    - Call the exported planner or operation through the generated binding.
    - Exercise ownership according to by-value or by-reference parameters.
    - Free every still-owned wrapper exactly once.
    - Cover introduced or changed public error behavior through the
      relevant generated-package consumer test path.
  - **Prohibited actions**
    - Do not substitute a Serde round trip followed by a direct Rust call.
    - Do not assume or claim that a repository-wide generated-package test
      harness exists.
    - Do not invent a generic harness instead of using the relevant existing
      consumer test and CI path.
- **Coverage gate:** `task rust:coverage:check` (llvm-cov + nextest, **90%** line floor in `nook-app/nook-platform/nook-core/coverage-floor.json`). Part of `task check` / CI. Below 90%, add Rust tests.
- **Fast tests:** `task rust:test` (nextest only, no coverage instrumentation).
- Use Playwright e2e for UI flows; do not duplicate domain rules in TypeScript tests.
