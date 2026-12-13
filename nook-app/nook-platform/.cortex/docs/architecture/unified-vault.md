# Unified Vault Architecture

## Overview

- **Provider-sync status:** Superseded. Event-log vaults use immutable YAML
  events under `meta-secret-nook/{identity_id}/{store_id}/events/`. See
  [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).
- **Historical scope:** Retain the scalar `vault_version` model as context for
  local projection and migration behavior.
  - This document defines the historical local-first **vault** and provider
    replica model.
- **Current ownership:** Identity, independent vault DEK, authorization grant,
  onboarding, and provider-mount ownership is defined in
  [identity-vault-architecture.md](identity-vault-architecture.md).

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
  - **New:** **Mounted replica targets** supplied to vault sync — many providers, one `store_id`; identity control logs may mount providers independently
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
  - Each entry holds passkey derivation metadata or a wrapped app key,
    plus a sealed signer. Keep `device_identity_wrapped` as a legacy
    protected record. A plaintext `device_identity_secret` blocks
    [generation migration](../../../../.cortex/docs/spec/simple-vault-migration.md#identity-and-provider-scope).
- **`device_id`**
  - **Value:** Short fingerprint
  - **Notes:** UI only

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
identity: each app key unwraps its own DEK envelope, and the keyring recovery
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

When comparing local vs remote vault blobs (`compare_vault_sync`):

```mermaid
flowchart TD
  A[Compare local vs remote] --> B{Byte-identical?}
  B -->|yes| U[unchanged]
  B -->|no| C{One side empty?}
  C -->|local empty| R[adopt_remote]
  C -->|remote empty| P[push_local]
  C -->|both have data| D{store_id match?}
  D -->|mismatch| E[error — different vaults]
  D -->|match| F{Compare vault_version}
  F -->|remote higher| R
  F -->|local higher| P
  F -->|equal, different content| X[conflict — user picks]
  F -->|equal, same hash| U
```

- **`unchanged`**
  - **Meaning:** Nothing to do
  - **Automatic?:** Yes
- **`adopt_remote`**
  - **Meaning:** Overwrite local with remote
  - **Automatic?:** Yes
- **`push_local`**
  - **Meaning:** Overwrite remote with local
  - **Automatic?:** Yes
- **`conflict`**
  - **Meaning:** Same version, diverged content
  - **Automatic?:** **No** — show resolution UI

**Conflict UI** offers exactly two choices:

1. **Keep local** — push local copy to remote (bumps version).
2. **Keep remote** — replace local with remote copy.

No automatic merge of secret records at this stage.

WASM export: `compare_vault_sync(local, remote)` for compare-only. Whole-blob
reconciliation is retained only as historical context; current replication
uses the event-log path.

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
  GetStarted --> ConnectProvider: recover identity
  CreateLocal --> Vault: session unlocked
  ConnectProvider --> Vault: identity recovered or joined
  Unlock --> Vault: device keys
  Vault --> Passkey: Lock (clear session + device identity)
  Passkey --> LoginGate
  LoginGate --> Unlock
  Vault --> SyncSetup: add sync provider (optional)
```

1. **Empty device:** protect the device, then choose cloud sync or
   local-only use. A direct `#enroll=` link opens the invitation flow.
2. **First visit:** [Simple setup](identity-vault-architecture.md#create-the-first-vault)
   offers discovery before cloud creation. The separate Landing → Sentinel
   handoff keeps its path chooser and deferred protection for Simple creation.
   Sentinel genesis waits for the roster before atomic creation.
   Recovery lists the
   identities the provider keeps without decrypting them, as
   [auth-providers.md](auth-providers.md#what-the-provider-already-holds)
   describes. Their vaults come with the recovered or joined identity; see
   [recover a keyring from a sync provider](identity-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
   and [sentinel-genesis.md](sentinel-genesis.md).
3. **Lock** (`VaultState.lockVault`) clears in-memory secrets and the device
   identity; user returns through the passkey gate
   ([vault-session-and-lock.md](vault-session-and-lock.md)).
4. **After unlock**, sync providers on Identity → Sync replicate the identity's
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

1. Read the local projection cache from `vault:{store_id}` (`read_local_vault_yaml`).
2. For each non-local provider in `nook_auth`: fan out via the live event-log path
   (`fanOutSyncToProviders` in `nook-web-shared` → core/wasm sync). Whole-blob
   reconciliation is retained only as historical/local-projection context; see
   [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).
3. Background fan-out is **quiet** (no per-provider toast spam); status bar shows `Syncing to {provider}…`.

Background **pull** (sync timer) reconciles every sync provider into the local vault, then `hydrateMultiDeviceState()` reads pending `joins:` from the unlocked session.

Manual **Sync all** in the status bar runs the same sync loop with user-visible toasts.

### In-memory sync tests

`MemoryVaultStore` in `nook-app/nook-platform/nook-core/src/sync/vault_sync_store.rs` is a HashMap-friendly stand-in for local IndexedDB and remote providers. `reconcile_vault_stores` and `fan_out_sync` apply the same actions as the web layer after I/O. Integration coverage lives in `nook-app/nook-platform/nook-core/tests/vault_sync_workflow.rs` (no browser required).

---

## 10. Implementation status

- **`vault_version` in YAML read/write**
  - **Status:** Done (#61)
- **`compare_vault_sync` in `nook-core`**
  - **Status:** Done (#61)
- **In-memory sync replication tests (`vault_sync_store`)**
  - **Status:** Done
- **`compare_vault_sync` WASM export**
  - **Status:** Done (#61)
- **Historical whole-blob reconciliation (apply in core)**
  - **Status:** Superseded by event-log replication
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
