# Vault Session, Lock, and Multi-Vault Model

## Overview

How Nook thinks about **vaults**, **sync providers**, **in-memory sessions**, the **Lock** action, and deleting a browser's local working copy.

Status: Active session and lock guidance with compatibility storage examples.
Immutable signed events are authoritative. YAML and scalar `vault_version`
material are derived projection, interchange, or migration context. See
[Vault Event Log](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).

**Related:** [unified-vault.md](unified-vault.md),
[secret-store-identity.md](../../../nook-core/.cortex/docs/architecture/secret-store-identity.md),
[auth-providers.md](auth-providers.md), and
[system architecture](../../../../.cortex/docs/architecture/system.md).

---

## 1. Core concepts

- **Vault**
  - **What it is:** One logical encrypted event store identified by `store_id`
  - **Persists when locked?:** Yes — signed encrypted events and derived projection
- **Local vault cache**
  - **What it is:** Derived local projection and event data for one `store_id`
  - **Persists when locked?:** Yes
- **Sync provider**
  - **What it is:** App-key-sealed connection state in IndexedDB
  - **Persists when locked?:** Yes — sealed credentials only
- **Local app key**
  - **What it is:** The app's hybrid age key, derived by passkey or unwrapped locally
  - **Persists when locked?:** Only derivation metadata or the wrapped key
    remains in `local_identity_keyring_v1`.
- **Unlocked session**
  - **What it is:** Vault keys + encrypted records in WASM; metadata page plus explicitly revealed records in Svelte
  - **Persists when locked?:** **No** — cleared on Lock
- **Sentinel genesis draft**
  - **What it is:** Pre-vault policy and verified participant public keys
  - **Persists when locked?:** Not a vault or unlocked session; persistence policy is a separate decision
- **Lock**
  - **What it is:** End session; return to login gate
  - **Persists when locked?:** N/A

`nook-auth2` owns the portable security and key-access primitives behind these
concepts:

- device identities;
- `auth:` envelopes;
- member roster encryption;
- passkey-PRF derivation and wrapping; and
- vault key resolution.

Sync providers remain separate replica credentials. They do not define how a
vault is unlocked.

```mermaid
flowchart TB
  subgraph user["User (mental model)"]
    V1[Vault A]
    V2[Vault B]
  end
  V1 --> P1[GitHub repo 1]
  V1 --> P2[Local cache]
  V1 --> P3[Google Drive]
  V2 --> P4[GitHub repo 2]
```

**Rules**

1. A **vault** is one `store_id` — one encrypted YAML file with its own secrets, devices, and version counter.
2. A vault may **replicate to many sync providers**. Each provider holds a copy
   of the same `store_id` blob. `vault_version` reconciles divergence. See
   [unified-vault.md](unified-vault.md).
3. A Sentinel genesis draft is not registered as a vault and cannot be selected,
   imported, opened, or synchronized before atomic genesis completes.
4. A user may **own many vaults** over time (work vs personal, migrated stores, etc.). Each vault is independent: different `store_id`, different unlock material, different provider set.
5. **Lock** does not delete vaults or providers — it drops vault keys, the
   current metadata page, any explicitly revealed records, and plaintext device
   identity from memory.
6. **Settings → Delete local vault data** is the destructive browser reset. It:

- first locks other open Nook tabs;
- zeroizes their WASM sessions;
- clears their tab-scoped storage; and
- waits for their storage work to drain.

The reset fails closed when safe cross-tab coordination is unavailable or a tab
does not acknowledge. It then:

- zeroizes the active WASM session;
- independently clears every object store in `nook_db`, `nook_auth`,
  `nook_file_sync`, and `nook_logs`;
- clears Web Storage, Cache Storage, and accessible site cookies; and
- returns to the landing page.

Cleanup continues after individual store failures. It reports the aggregate error
from a locked state.

It never deletes:

- remote sync replicas;
- platform-authenticator passkeys; or
- the separately isolated browser-extension origin.

---

## 2. Lock semantics

**User action:** Header **Lock vault** (`header-lock-vault-btn`) while authenticated.

**Implementation:** `VaultState.lockVault()` → `set_vault_session_locked(true)` + `clearUnlockedSession()`:

**Cleared from memory**

- `isAuthenticated`, current metadata page, revealed records
- WASM vault keys + `VaultCrypto` via `reset_vault_session()`
- WASM device identity via `lock_device_identity()`
- Pending joins / roster UI cache
- Settings / help panels

**Kept on disk**

- `nook_db` vault blobs + registry
- `local_identity_keyring_v1` in `nook_db`, including each entry's
  `wrappedAppKey` and sealed signer
- WebAuthn credential in the platform authenticator
- `nook_auth` sync provider list and sealed credentials

**Refresh:** `sessionStorage` flag `nook_vault_session_locked` blocks `shouldAutoUnlock()` until the user unlocks again (`markVaultUnlocked()` clears the flag). Device-key vaults still auto-unlock on reload when the user did **not** lock.

- **Unlock ordering:** Run `loadProviders({ ensureLocalRow: false })` before
  `markVaultUnlocked()` for device-key unlock.
  - Load only the persisted provider snapshot.
  - Do not create a local provider row during unlock.
  - Use `syncProviders` for fan-out after local save.
  - Unlocking that path earlier lets a fast edit push with an empty provider
    list and leave the remote event log stale.
- **Post-lock action:** Keep the app in **`LoginGate`** without opening a passkey
  prompt.
  - When the user chooses **This device's keys**, use the stored method. Start passkey
    authorization directly from that click for a passkey record. For a device passphrase
    record, ask for the five words and clear input when the attempt ends.
  - On success, restore identity in WASM memory and continue the same unlock
    action automatically.
  - Keep `DeviceProtectionGate` in `PasskeyAuthOverlay` as the interactive
    surface for passkey recovery and failed or
    cancelled passkey attempts.
- **Gate meaning:** Present **Device setup — Step 1 of 2**, not vault login.
  - Explain that it prepares or unlocks the browser's protected device identity.
  - Explain that vault selection, vault creation, or keyring recovery follows.
  - Default to passkey PRF. Allow device passphrase enrollment only for a new wrapped
    key. Never change methods after failed authorization.
  - Vault creation reuses that persisted choice and does not render another
    selector.
- **Missing local protection record:** Show **Authenticate** as the primary action.
  - Launch discoverable-passkey recovery immediately without a second
    confirmation widget.
  - Keep passkey creation as an explicit secondary choice.
  - Hide device mode and label controls until the user chooses creation.
  - Never auto-create after failed or cancelled authentication. WebAuthn cannot
    reliably distinguish no matching passkey from cancellation, timeout, or
    authenticator refusal.
- **Known passkey protection:** When the selected local key store entry's
  `wrappedAppKey` identifies passkey protection, use the gate only for
  retry or recovery after failed direct authorization.
  - Show authorization only and never render passkey creation.
- **Visual ownership:** When embedded in `PasskeyAuthOverlay`, let the overlay
  own the only visible border, radius, and elevation.
  - Keep the embedded gate flat.
- **Browser limitation:** Browsers cannot generally enumerate whether an RP has
  a discoverable passkey.
  - Keep an explicit existing-passkey recovery action in the missing-record
    state.

- **Multiple local vaults** → vault picker (`login-vault-picker`); unlock chosen vault.
- **Single local vault** → unlock with device keys.
- **No local vault yet** → create on device, or recover or join a keyring
  from a sync provider; its vaults come with it, as
  [recover a keyring from a sync provider](keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
  states. Choosing Simple creates locally. Choosing Sentinel starts
  the pre-vault reverse-onboarding ceremony in
  [sentinel-genesis.md](sentinel-genesis.md).

- **Provider recovery:** Connecting a sync provider for recovery lists the
  keyrings it holds, read without any key. It never discovers or opens one
  vault on its own.
  - Treat discovery as a bounded busy operation.
  - An empty recovery listing ends discovery before device authorization.
    The user can pick another provider. An eligible initial Drive recovery
    also offers the explicit
    [Create a keyring](auth-providers.md#create-a-keyring-from-an-empty-drive-listing)
    action before device authorization.
  - Keyring recovery uses the website's passkey. The website never
    asks the extension for its key.
  - A recovered or joined keyring keeps the provider and lands on the
    keyrings page; its vaults open from its card.
- **Staged credential continuity:** Device authorization may reload sealed
  provider state.
  - Keep the exact staged credentials or local-folder handle in memory.
  - After successful authorization, resume the staged recovery or the
    first-run setup chosen after an empty Drive listing. Reuse the staged
    sign-in.
  - Never call provider connect first and expose internal
    `authorization_required` to the user.
- **Login workflow choice:** Present **Open existing** and **New vault** as
  mutually exclusive workflows. New vault only creates a vault.
  - With local vaults, default to Open existing: choose a vault, then authorize
    its unlock.
  - New vault replaces open/unlock controls while selected.
  - Provider recovery is the keyrings page's **Recover keyring**, never a
    workflow inside New vault.
- **Lock purpose:** Treat Lock as the safe “step away from this browser” action.
  It keeps the encrypted database file like password-manager logout.

### Extension device session

- **Session lifetime:** The extension has a separate, revocable device identity.
  - After local authorization, keep it in WASM memory in an offscreen
    document for 15 minutes.
  - Reopening the side panel or the authentication tab does not repeat the
    ceremony.
- **Persistence boundary:** Never persist decrypted identity or passkey
  PRF output to `chrome.storage`.
  - Expiry or browser shutdown zeroizes the manager and requires authorization
    again.
- **Separate apps:** The website and the extension are separate apps, each
  with its own app key and protection method.
  - Each app locks and unlocks on its own. A lock on one never locks the
    other.
  - The website's **Unlock** asks only for the website’s own unlock method.
    It never asks the extension for its key or waits on the extension.

---

## 3. Multiple vaults on one browser (#120)

- **Local cache**
  - **Behavior:** Multiple `vault:{store_id}` blobs + `vault_registry` in `nook_db`
- **Login gate**
  - **Behavior:** Vault picker when >1 vault: open / create new; provider recovery is the keyrings page's **Recover keyring**
- **Sync providers**
  - **Behavior:** Mount the keyring; each replicates every vault of it in that vault's own namespace
- **Lock / switch**
  - **Behavior:** Clears session; vault chooser when multiple vaults exist

Vault projection caches use `vault:{store_id}`. Code: `nook-app/nook-platform/nook-wasm/src/storage/indexed_db.rs`, `LoginVaultPicker.svelte`.

---

## 4. Sync providers ≠ separate vaults

- **Create a vault**
  - **Correct action:** Login → **Create vault** (starts in this browser)
- **Create a Sentinel vault**
  - **Correct action:** Login → **Create vault** → Sentinel policy and reverse onboarding; no provider until atomic genesis is complete
- **Replicate this vault**
  - **Correct action:** Settings → Sync providers → Add GitHub / Drive
- **Bring vaults kept elsewhere to this browser**
  - **Correct action:** Keyrings page → **Recover keyring**; recover the keyring with its passkey or a recovery passphrase, or ask to join it. Its vaults come with it
- **Provider or folder holds several keyrings**
  - **Correct action:** Nook lists the keyrings, each with its device and vault counts and one decision. See [provider-keyring-decisions.md](provider-keyring-decisions.md)
- **Provider holds another keyring**
  - **Correct action:** Recover it or ask to join it; none of its vaults is imported or opened on its own

A sync provider keeps keyrings, not vaults, as
[recover a keyring from a sync provider](keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
states. A second vault of the keyring writes beside the first in its own
namespace (`meta-secret-nook/{identity_id}/{store_id}/`); Nook never merges
unrelated vaults. See [unified-vault.md](unified-vault.md).

---

## 5. UI surfaces

- **Header Lock / Switch vault**
  - **Purpose:** End session; switch vault when multiple exist
- **Login gate chooser**
  - **Purpose:** Vault picker, create local vault, or recover a keyring from a sync provider
- **Settings → Sync providers**
  - **Purpose:** Manage the keyring's mounts; one the open vault's mode cannot use is marked unavailable for it
- **Settings → Delete local vault data**
  - **Purpose:** Remove every Nook vault and credential persisted by this browser; remote replicas remain

**Test ids:** `header-lock-vault-btn`, `header-switch-vault-btn`, `login-vault-picker`, `login-vault-option`, `login-create-additional-vault-btn`, `unlock-vault-btn`, `login-create-device-vault-btn`, `login-connect-storage-btn`, `add-provider-btn`.

---

## 6. Security notes

- Lock must clear WASM session state. Never rely on hiding UI alone.
- The unlocked WASM session retains encrypted record payloads, not a plaintext
  `Database`.
- Local `secret_search_v2:{store_id}:{bucket}` records store independently
  encrypted list/search fields. These include site, username/account, titles,
  issuer, expiry, masked card/file metadata, and ids/types.
- Plaintext catalog rows exist only in unlocked WASM memory.
- The catalog never contains passwords, API keys, note bodies, seeds, full card
  numbers, OTP seeds, passkey private keys, backup codes, or file contents.
- Existing vaults build the catalog once. Later reconciliation decrypts only new,
  changed, or invalid rows and re-encrypts only affected ID-derived buckets.
- Search scans authenticated pre-normalized catalog text. It does not decrypt vault
  records.
- Reveal and secret copy decrypt exactly one full record. Hide, action
  completion, page/search replacement, and lock free it.
- The wrapped device key and encrypted blobs remain after lock. The plaintext
  device identity is zeroized and requires local authorization again
  depending on the stored wrapper.
- Sync provider tokens in `nook_auth` remain after lock. They are storage
  credentials, not vault keys.
- Vault authentication/authorization belongs to `nook-auth2`. Sync provider
  replication belongs to `nook-core`/`nook-wasm` sync and storage adapters.
- Sentinel provider access never replaces participant quorum. Possessing a remote
  replica without `T` valid participant contributions must not produce an
  unlocked session.
