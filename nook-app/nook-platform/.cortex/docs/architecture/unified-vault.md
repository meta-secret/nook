# Unified Vault Architecture

## Overview

- **Provider-sync status:** Superseded. Event-log vaults use immutable YAML
  events under `meta-secret-nook/{identity_id}/{store_id}/events/`. See
  [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).
- **Historical scope:** Retain the scalar `vault_version` model as context for
  local projection and migration behavior.
  - This document defines the historical local-first **vault** and provider
    replica model.
- **Current ownership:** Keyring, independent vault DEK, authorization grant,
  onboarding, and provider-mount ownership is defined in
  [keyring-vault-architecture.md](keyring-vault-architecture.md).

**Related:** [auth-providers.md](auth-providers.md),
[vault-session-and-lock.md](vault-session-and-lock.md),
[secret-store-identity.md](../../../nook-core/.cortex/docs/architecture/secret-store-identity.md),
and [system architecture](../../../../.cortex/docs/architecture/system.md).

---

## 1. Problem with the old model

Previously each saved **storage provider** could point at a **separate vault file**. Login treated provider choice as vault selection — duplicate databases, confusion when switching GitHub repos, and provider-scoped sync.

---

## 2. Target model

```mermaid
flowchart TB
  subgraph vault["Vault (store_id)"]
    V[nook-projection.yaml]
  end
  subgraph local["Browser"]
    L[nook_db vault:{store_id} — local cache]
    S[Unlocked session — memory only]
  end
  subgraph sync["Replication providers (neutral transports)"]
    G[GitHub]
    D[Google Drive]
  end
  L --- V
  V <-->|"vault_version sync"| G
  V <-->|"vault_version sync"| D
  S --> V
```

- **Vault**
  - **Old:** Implicit per provider
  - **New:** Explicit logical DB (`store_id`); user may have **many vaults** over time ([vault-session-and-lock.md](vault-session-and-lock.md))
- **Primary copy**
  - **Old:** Immutable provider event log
  - **New:** Local IndexedDB (`vault:{store_id}`) projection cache for the active vault
- **Unlock**
  - **Old:** Provider-first wizard
  - **New:** Login gate: unlock local cache or connect provider to fetch a vault
- **Sync providers**
  - **Old:** Vault selectors
  - **New:** **Mounted replica targets** supplied to vault sync — many providers, one `store_id`; keyring control logs may mount providers independently
- **Lock**
  - **Old:** N/A
  - **New:** Clear decrypted session; encrypted vault + providers remain
- **Conflict handling**
  - **Old:** Last poll wins
  - **New:** Explicit user choice on version tie

**Today:** one active vault per browser profile. **Target:** vault picker after lock for users with multiple `store_id`s on the same device.

---

## 3. Local-first storage

### IndexedDB layout (`nook_db`)

- **`vault:{store_id}`**
  - **Value:** UTF-8 vault YAML
  - **Notes:** Derived local projection cache
- **`local_identity_keyring_v1`**
  - `LocalKeyStoreV2` holds entries with passkey derivation metadata or
    a wrapped app key, plus a sealed signer. The key name is stable.

A local vault persists independently of provider connections. First-run
discovery can adopt an existing keyring without creating a local vault.

### IndexedDB layout (`nook_auth`) — sync providers only

Canonical layout and field list: [auth-providers.md](auth-providers.md) §2.

- **Database / store / key**
  - **Value:** `nook_auth` / `auth` / `providers`
- **Value**
  - **Value:** `{ providers: StorageProvider[], activeVaultStoreId?: string }`

Types are Rust/Tsify (`StorageProvider`, `OAuthFileConfig`, …), not a separate
hand-authored TypeScript interface. Provider credentials are **sync
convenience**, not vault encryption. Vault keys open only through the
keyring: each app key unwraps its own DEK envelope, and the keyring recovery
passphrase adds a new app key when every device is lost.

---

## 4. Vault versioning

Every vault YAML carries a monotonic counter:

```yaml
vault_version: 42
store_id: store_SMypl8K0w9Y
secrets:
  - id: secret_k9Qx2mNp4Rt
    ...
```

- **Genesis**
  - **Behaviour:** `vault_version: 1` on first persist
- **Every save**
  - **Behaviour:** Increment before write

Implementation: `nook-app/nook-platform/nook-core/src/vault/vault_format.rs` (`read_vault_version`), `nook-app/nook-platform/nook-core/src/sync/vault_sync.rs`.

---

## 5. Sync reconciliation

Whole-vault comparison serves the WASM export and Rust in-memory stores.
Live providers replicate [signed events](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#provider-synchronization).

### Snapshot validation

Empty or whitespace-only input becomes `VaultSyncSnapshot::Empty`.
This absent snapshot cannot supply a write. A valid vault with no records
is still present. `VaultSyncSnapshot::Stored` holds its validated
`VaultSyncBlob`.

Before comparing snapshots, `nook-core` decodes each nonblank input as a
[current V2 projection](../../../nook-core/.cortex/docs/architecture/vault-schema-versioning.md#version-axes).
It requires an assigned `StoreId` and checks the encrypted storage envelopes
without decrypting records. Invalid input fails even when both inputs are
identical or the other side is absent. Two present snapshots must have the
same `store_id`.

- Only content comparison and SHA-256 hashing trim surrounding whitespace.
  Parsing and writes preserve the original YAML bytes, including final
  newlines.
- `vault_content_hash` and `update_provider_sync_metadata` also reject
  malformed nonblank input. For an absent snapshot, Rust hashes the empty
  byte sequence and retains the previous vault version in sync metadata.
  If the provider reports no revision, the previous revision stays intact.

### Comparison outcomes

The WASM export `compare_vault_sync(local, remote)` returns an action
without writing either side. It has no common checkpoint.

- **`unchanged`** applies when both snapshots are absent or their trimmed
  bytes match. Equal versions with matching hashes also yield `unchanged`.
- **`adopt_remote`** applies when only the local snapshot is absent or
  the remote `vault_version` is higher.
- **`push_local`** applies when only the remote snapshot is absent or
  the local `vault_version` is higher.
- **`conflict`** means the versions match but the content hashes differ.

Rust callers can supply the last common content hash as a checkpoint.
For two present snapshots with different hashes, it takes precedence over
`vault_version`. If one side still matches the checkpoint, the changed side
wins even at a lower version. If neither matches, the result is `conflict`.

### In-memory writes

Only a prepared push or adoption can commit the inspected pair. A conflict
requires an explicit choice. Cancelling leaves both stores intact.

- **Keep local** prepares a push. Committing copies the local YAML to the
  remote store and advances only the provider revision. The copied
  `vault_version` stays unchanged.
- **Keep remote** prepares an adoption. Committing copies the remote YAML
  and its exact provider revision to the local store.

A direct guarded write also rejects a different `store_id`. If the trimmed
content already matches, the remote keeps its original bytes and revision
even when the expected revision is stale. A change requires the expected
revision to match the current provider revision.

---

## 6. Connect / unlock / lock flow

```mermaid
stateDiagram-v2
  [*] --> CheckLocal: app init
  CheckLocal --> GetStarted: no local vault
  CheckLocal --> Passkey: local vault exists
  GetStarted --> Passkey: set up this device
  Passkey --> StorageChoice: device protected
  Passkey --> Unlock: authorize existing vault
  StorageChoice --> CreateLocal: local only, confirm vault name
  StorageChoice --> Discover: choose cloud
  Discover --> Invite: adopt or finish joining, sync
  Discover --> CreateCloud: choose new keyring, confirm vault name
  CreateCloud --> Invite: synced
  GetStarted --> ConnectProvider: recover keyring
  CreateLocal --> Vault: session unlocked
  ConnectProvider --> Vault: keyring recovered or joined
  Unlock --> Vault: device keys
  Vault --> Passkey: Lock (clear session + device identity)
  Passkey --> LoginGate
  LoginGate --> Unlock
  Vault --> SyncSetup: add sync provider (optional)
```

1. **Empty device:** protect the device, then choose cloud sync or
   local-only use. A direct `#enroll=` link opens the invitation flow.
2. **First visit:** [Simple setup](keyring-vault-architecture.md#create-the-first-vault)
   offers discovery before cloud creation. The separate Landing → Sentinel
   handoff keeps its path chooser and deferred protection for Simple creation.
   Sentinel genesis waits for the roster before atomic creation.
   Recovery lists the
   keyrings the provider keeps without decrypting them, as
   [auth-providers.md](auth-providers.md#what-the-provider-already-holds)
   describes. Their vaults come with the recovered or joined keyring; see
   [recover a keyring from a sync provider](keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
   and [sentinel-genesis.md](sentinel-genesis.md).
3. **Lock** (`VaultState.lockVault`) clears in-memory secrets and the device
   identity; user returns through the passkey gate
   ([vault-session-and-lock.md](vault-session-and-lock.md)).
4. **After unlock**, sync providers on Keyring → Sync replicate the keyring's
   control log and **every** vault it owns.

Device-key multi-device flows use the `auth:`, `joins:`, and `members:` sections.

---

## 7. Security notes

- App keys, DEKs, and recovery passphrase words never leave WASM; an app key
  unwraps its vault DEK envelope there.
- Sync provider tokens (GitHub PAT, OAuth) remain in `nook_auth` — compromise exposes encrypted blob access, not plaintext.
- `store_id` mismatch between local and remote is a hard error — prevents accidental cross-vault overwrite.
- Conflict resolution is explicit — Nook never silently merges diverged vaults.

---

## 9. Fan-out sync on mutation

After any local vault save (secret CRUD, join approve/deny, device roster change — phased rollout), the web layer pushes to **all connected sync providers**:

- `fanOutSyncToProviders` in `nook-web-shared` uses the [event log](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).
  The local projection cache supplies sync metadata. Providers never receive
  the projection as a snapshot.
- Background fan-out is **quiet**. The status bar shows `Syncing to {provider}…`.

Background **pull** (sync timer) reconciles every sync provider into the local vault, then `hydrateMultiDeviceState()` reads pending `joins:` from the unlocked session.

Manual **Sync all** in the status bar runs the same sync loop with user-visible toasts.

### In-memory sync tests

[`MemoryVaultStore`](../../../nook-core/src/sync/vault_sync_store.rs) models
one local or remote snapshot. `VaultSyncPair::prepare` binds a decision to
the inspected stores. `VaultSyncFanOut::run` visits providers in key order
without a common checkpoint. The [workflow tests](../../../nook-core/tests/vault_sync_workflow.rs)
exercise these operations without a browser.

---

## 10. Implementation status

- **`vault_version` in YAML read/write**
  - **Status:** Done (#61)
- **Whole-vault comparison in `nook-core`**
  - Implemented for validated snapshots and explicit absence.
- **In-memory sync tests (`vault_sync_store`)**
  - Cover pair preparation, conflict choices, guarded writes and fan-out.
- **`compare_vault_sync` WASM export**
  - **Status:** Done (#61)
- **Whole-vault provider replication**
  - Superseded by event-log replication.
- **Version increment on save**
  - **Status:** Done (#61)
- **Local-first login gate**
  - **Status:** Done (#71, Phase 1)
- **Sync providers in Settings**
  - **Status:** Done (#72, Phase 2)
- **Session-independent sync I/O (`sync_io.rs`)**
  - **Status:** Done (#72)
- **Conflict resolution UI**
  - **Status:** Done (#73, Phase 3)
- **Fan-out sync after secret CRUD**
  - **Status:** Done (#74, Phase 4)
- **Local-first status bar**
  - **Status:** Done (#74, Phase 4)
- **Onboard / enrollment QR (local-first)**
  - **Status:** Done (#75, Phase 5)
- **Help page rewrite**
  - **Status:** Done (#76, Phase 6)
- **Join sync propagation**
  - **Status:** Done (#77, Phase 7)
