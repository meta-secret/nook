# Keyring, App Keys, Passkeys, and Vault DEKs

## Overview

**Status:** Implemented.
The local keyring directory, keyring-owned DEKs, and the replicated
[keyring control log](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md)
are implemented. Device onboarding and sync-provider mounts are keyring-level.

Nook distinguishes a person, keyrings, passkeys, app keys, sync providers,
and vaults. None of these names are interchangeable.

## Normative vocabulary

- **Person / user**
  - **Meaning:** The human operator. One person may own or join multiple keyrings.
- **Keyring**
  - **Meaning:** Logical authorization subject. Its members hold grants for the vaults it controls.
- **Passkey / device key**
  - **Meaning:** A WebAuthn PRF credential protects the local app key.
- **Device passphrase**
  - **Meaning:** Five generated words unwrap one local app key. They grant no recovery membership.
- **App key**
  - **Meaning:** Installation-local asymmetric key for Simple, Sentinel, or the web extension. Use `AppKey` in Rust.
- **`app_id`**
  - **Meaning:** Stable id for one app-key installation. Use `AppId` in Rust.
- **Installation**
  - **Meaning:** Browser-origin or extension storage context that holds one protected app private key per local keyring.
- **Sync-provider mount**
  - **Meaning:** Replication transport for a keyring control log or vault event log. Not authority.
- **Vault**
  - **Meaning:** Encrypted secret event log addressed by `store_id`. It cannot exist without an authorizing keyring.

Use `Keyring` for this subject throughout Rust, WASM and the app. A
`KeyringId` identifies it and a `KeyringMember` binds an app's public keys.
`KeyringDirectoryV1` records local keyrings and the current selection.
`LocalKeyStoreV2` holds protected app and signing keys for this installation.
`KeyringEvent` records signed changes. `KeyringControlEpoch` tracks keyring
authority separately from each vault's key epoch.

Use the same terms in modules, files, fields, APIs and tests. Keep published
names at the wire boundary only. For example, `Keyring.keyring_id` serializes
as `identity_id` and `KeyringDirectoryV1.keyrings` as `identities`.
Preserve `device_id` where a signed wire format uses that field.
Do not expose a second Rust name for the same installation.

## Domain map

```mermaid
flowchart TD
    subgraph UserDevice["User & Local Device"]
        Person["Person (User)"]
        Passkey["WebAuthn PRF passkey"]
        AppKey["Local App Key (app_id)<br/>(Private key in memory)"]
        Person -->|"authenticates with"| Passkey
        Passkey -->|"derives or unwraps"| AppKey
        Person -->|"enters"| DevicePassphrase["Local device passphrase"]
        DevicePassphrase -->|"unwraps"| AppKey
    end

    subgraph KeyringDomain["Keyring Domain"]
        Keyring["Keyring (A, B, ...)"]
        KeyringLog["Signed Keyring Control Log<br/>(Members, public keys, mounts)"]
        DekEnvelopes["Per-Vault DEK Envelopes<br/>(DEK encrypted to App Public Keys)"]

        Person -->|"owns or joins 0..n"| Keyring
        Keyring -->|"governed by"| KeyringLog
        Keyring -->|"generates & owns"| DekEnvelopes
        AppKey -.->|"public key registered in"| KeyringLog
        AppKey -->|"unwraps DEK from"| DekEnvelopes
    end

    subgraph VaultDomain["Vault Domain"]
        Vault["Vault (store_id)"]
        VaultLog["Encrypted Vault Event Log<br/>(Secrets, event DAG, projection)"]

        Keyring -->|"authorizes & owns"| Vault
        Vault -->|"contains"| VaultLog
        DekEnvelopes -->|"provides DEK to decrypt"| VaultLog
    end

    subgraph ReplicationDomain["Replication Transport"]
        Provider["Replication Provider<br/>(GitHub, Drive, etc.)"]
        Provider -->|"syncs"| KeyringLog
        Provider -->|"syncs"| VaultLog
    end
```

## Keyring domain

A keyring is a logical account.
A person may keep separate keyrings for personal, work, family, or recovery
contexts.

A keyring must have a protected local app key before it may create
a vault. See [local protection](../../../../.cortex/docs/spec/devices-and-access.md#keyring-and-access-model).
The app public key is a member of the keyring.

The [keyring control log](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md)
owns:

- a stable keyring id;
- app-key members (`app_id`, hybrid age recipient, Ed25519 signing
  public key, label), one-time invites, and revocations;
- zero or more labelled recovery passphrases: members on no device whose
  private keys are sealed under generated words;
- per-vault DEK records: vault `store_id` plus envelopes of that vault DEK to
  each active member's public key, per vault key epoch;
- zero or more credential-free sync-provider mounts.

Passkey credential records stay in local storage. Vault names live in the
local vault registry and encrypted vault metadata. An explicitly named
keyring can publish its name in the
[signed keyring log](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#readable-keyring-names-in-the-signed-log).

Private app keys never enter the replicated keyring record. A recovery
passphrase's keys enter it only sealed under its words; see
[recover a keyring with a recovery passphrase](#recover-a-keyring-with-a-recovery-passphrase).
The `local_identity_keyring_v1` record binds each keyring ID to
passkey derivation metadata or one wrapped app key.
Each entry also stores an app-key-sealed event-signing seed.
The browser writes the local key store and directory in one IndexedDB transaction.
App-key-sealed sync-provider snapshots use the same app ID as their storage
scope. Switching keyrings cannot attempt to open another keyring's provider
credentials or overwrite them.
After an Add keyring protection action persists and adopts another app key,
the browser clears the prior decrypted provider grants and provider drafts.
Cancellation or failure preserves the prior session.
Activation requires a protected signer bound to the unlocked app key.
The event-log session caches only the signing public key for preliminary
checks and history. Open the signer from the protected local key store for each
signature, including genesis. Stop if protection disappears or changes.
Extension import binds the grant's protected local key store entry before importing
event bytes or provider state. A blocked activation leaves both untouched.
An extension grant imported for another app ID becomes the persisted local
selection. Any different unlocked app-key session is cleared before import
success so extension status cannot claim a usable session for the wrong grant.

### Local directory phase

The IndexedDB key `identity_directory_v1` selects `KeyringDirectoryV1`.
The original JSON has no version field. Keep this key bound to that
shape. The protected local key store has its own format and version.

The [Rust owner](../../../nook-auth2/src/auth/keyring_directory.rs)
resolves the typed directory with `.curr()` before validating it.
A member's signing public key keeps the original V1 scalar encoding
when present. Reading the directory or checking it during a browser
layout migration never rewrites it.

The directory stores the following values.

- Zero or more `Keyring` values. A fresh record can reserve its
  app key for [join requests](provider-keyring-decisions.md#ask-to-join).
  The optional `reserved_joins` list stores only signed join request
  event IDs. Each ID binds the target keyring through the event content.
  The list stores no separate target IDs or provider information.
  Missing lists default to empty and empty lists are omitted on write.
  This requires no IndexedDB version change.
- An explicit `Empty` or `Selected(keyring_id)` state.
- App IDs retired by destructive local recovery.

Reject repeated keyring IDs and duplicate ownership of an app key. A valid directory remains usable without decoding a
malformed or future pending-genesis marker.

Each keyring member stores its hybrid age recipient (ML-KEM-768 + X25519)
and Ed25519 event signing public key. A member whose signing key is unavailable
cannot enter a new signed Simple-vault genesis roster until the local signer
supplies that public key.

Destructive device recovery retires only the explicitly targeted local app key
whose protection became inaccessible.
The target comes from the initiating tab's rendered local key store snapshot,
not the directory selection shared by concurrent tabs.
It removes that local key store entry and its sealed signing seed in one transaction.
It preserves unrelated local keyrings.
It fails before writing when the versioned local key store is malformed, unsupported,
or inconsistent with the directory.
If the directory is unreadable but the independently validated local key store remains
valid, recovery performs a safe full local-keyring reset because scoped
keyring ownership cannot be established.
It preserves a Simple genesis marker owned by a surviving local key store entry.
It rejects scoped recovery when a pending Sentinel finalization marker cannot
be attributed to one keyring safely.
When another local keyring remains, recovery removes only the retired app
key's provider snapshot.
If later provider cleanup fails, a retry resumes the app ID recorded by the
durable recovery marker. It does not reinterpret the new directory selection as
the recovery target.
Keyring creation and activation remain blocked until that marker is removed,
so a stale cleanup cannot delete a replacement keyring's provider credentials.
The locked recovery entry point uses the initiating manager's retained app ID
first. Only a new manager without retained scope consults persisted selection.
It does not retire paired website, extension, or peer installation keyrings.
A malformed retired-app ledger cannot block recovery.
Recovery replaces it with valid retirement evidence before a replacement
keyring may enroll.

- **Directory concurrency:**
  - Apply every directory update in one IndexedDB read-write transaction.
  - Prevent concurrent tabs from overwriting keyring creation, selection,
    membership, or DEK changes.
  - Treat persisted selection as a new-session default, not live-session
    authority.
  - Resolve an already-open manager's vault creation and keyring mutations
    from its authenticated app key when another tab changes selection.
  - Carry the manager's actual private-key unlock state into combined directory
    snapshots. A retained public app ID is keyring scope, not unlock proof.
  - Load each local keyring's vault-access rows from only its own app-scoped
    descriptive profiles.
- **Vaults that arrive with a keyring:**
  - A provider's vaults reach this browser only with their recovered or
    joined keyring, as
    [recover a keyring from a sync provider](#recover-a-keyring-from-a-sync-provider)
    states. No vault is imported on its own.
  - Require the authorized app key to belong to the importing keyring.
  - Reject the roster snapshot if its event index names a missing event or an
    invalid event ID.
  - Reject matching event rows absent from the index.
  - Parse every event row and require its computed event ID to match the index
    and row key before treating it as authorization evidence.

#### Verified vault reconciliation

For Simple vaults, `nook-core` derives `VerifiedVaultReconciliation` from
one strictly loaded and verified event graph. Apply the
[checkpoint visibility rules](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#event-identity)
before deriving the proof. Keep its fields private and forbid deserialization,
unchecked trait implementations and test bypasses. The wire format stays unchanged.

- Match the signed `store_id` to the expected vault. Bind the sole causal
  head, projected key epoch and signed rotation history to the same proof.
- Replay approvals and revocations once to bind the app identity, active
  members and both app envelopes (`secrets_key` and `members_key`). Without
  an active app grant, return `VaultReconciliation::LocalOnly` and issue no DEKs.
- Require an exact match for the selected app and each local recipient
  against an active signed approval. Check the app ID, auth ID, encryption
  public key and Ed25519 signing public key. Local membership and stale
  encrypted auth rows cannot authorize a grant.

The proof owns import and reconciliation, including directory updates.
Callers cannot supply the evidence as separate fields. Use the vault's
existing owner or, for an unowned vault, the app's existing keyring.
Require signed ancestry to advance across missed rotations. Reject stale
or mismatched evidence without changing the keyring or directory.
Skip the grant update when recipients, epoch and keys already match.

### Pending keyring operations

`nook-wasm` keeps each resumable operation under a versioned IndexedDB
key. The key selects the payload. Keep the state tags inside the JSON
bound to that payload's existing format.

- `pending_simple_genesis_v1` selects `PendingSimpleGenesisV1`.
- `pending_identity_reconciliation_v2:{store_id}` selects
  `PendingKeyringReconciliationV2`. Recovery targets this prefix only.
- `pending_local_identity_recovery_cleanup_v1` selects
  `LocalKeyringRecoveryV1`. Require `retired_app_id` and
  `has_remaining_local_identities`. A null ID explicitly records an
  unattributed installation. A missing field is invalid. Recovery can
  resume cleanup for the original target after an interruption.

#### Simple genesis marker

- Store `pending_simple_genesis_v1` in IndexedDB before any event-log state.
- Record `storeId`, `identityId`, `createdAt`, and `eventState`.
- Resume the same store and keyring binding after a reload.
- Block local keyring creation and activation while a Simple or Sentinel
  genesis transition or local recovery cleanup remains pending.
- Remove the marker with a compare-and-delete transaction after verified
  connect completes.
  - An older tab cannot delete a newer genesis marker.
- Let the marker own the genesis timestamp and complete signed event lifecycle.
- Set `eventState` to `awaiting-event` or `event-pinned`.
  - The pinned variant owns the signed `eventYaml` and an app-key-sealed
    `signingSeedEnvelope` before the first event-log write.
  - The app key can resume the exact signer and event after a reload.
- Decode the marker strictly: a missing field or unknown event state is an
  error, and older marker shapes are not upgraded.

#### Recovery and reconciliation

Destructive recovery clears keyring ownership atomically while retaining a
fail-closed ledger of retired app IDs. Tabs quiesce before recovery. Separate
auth cleanup remains retryable after a partial failure. The exclusive recovery
lock advances the storage generation on success or failure. The initiating tab
adopts that generation before it performs another queued storage operation.

Import requires an enrolled app key, matching authorization and public
key, a valid DEK grant and a known checkpoint epoch. A new grant can be
pending its first checkpoint, but cannot authorize an import in that
state. Locked remote sync persists the verified projected epoch before
self-enrollment can append a membership event.

The V2 marker constrains [verified reconciliation](#verified-vault-reconciliation)
across reloads. It cannot authorize a grant.

- Resume rotation first for `prepared` or `epoch-committed` markers.
- Require a `committed` marker to match the vault, signed rotation trigger
  and checkpoint, including the previous key epoch and checkpoint.
- After the directory write succeeds durably, compare and delete only the
  exact marker bytes that matched. Preserve any successor marker. Cancellation
  or a failed write leaves the marker in place.

The local directory caches the replicated keyring control log. Keyring sync
applies the log's members and DEK envelopes to the matching local record.

## DEK ownership

The keyring generates each vault DEK.
The keyring stores envelopes of that DEK to every current app public key.
The vault does not own a standalone DEK.
The vault cannot be created without a keyring that already has:

1. at least one key; and
2. a generated DEK for that vault.

When an app key is added or removed, the keyring re-wraps or drops DEK
envelopes in its control log.
The vault event log does not need an approver-written membership change.
A joined app key self-enrolls into each Simple vault log with the DEK it
already holds, and a revocation rotates each vault before its next write.

Rejected model: vault stores keyring-versioned DEK blobs that rewrite on every
key add.

Import requires verified keyring membership and the signed vault state.
Never synthesize a keyring from projection `auth:` or `members:` rows.

## Vault domain

A vault owns:

- `store_id`;
- secret ciphertext under the keyring-supplied DEK;
- signed vault event log and projection;
- a reference to its authorizing keyring.

A vault does not own the member roster as authority.
Passwords and other secret items remain vault content.

Unlock path:

1. A passkey derives or unwraps the local app key, or a device passphrase unwraps it.
2. The app key opens the keyring's sealed signing seed and the
   keyring-held DEK envelope for that vault.
3. The DEK decrypts vault secrets.

## Passkey locality

WebAuthn backup eligibility remains browser-reported evidence.
A synced passkey has provider availability, not one asserted laptop location.
A synced passkey may unlock an installation's wrapped app key.
It does not copy the app private key between installations.

A passkey-derived member derives its event signer from the passkey too.

- **Derivation**
  - The PRF output yields the app key and the Ed25519 signing seed through
    HKDF-SHA256, each under its own label.
  - Seal the signing seed to the app key as for any member. Release the
    plaintext seed when the operation ends.
- **Creation**
  - Every passkey-derived member signs with its derived signer, so the
    keyring log lists a signer the passkey can re-derive.
  - A passkey-wrapped random app key keeps its own
    installation signer. One signer per app key keeps a revoked
    installation's signatures revoked.
- **Restoration**
  - The passkey restores its member on another browser: app key and signer.
  - A member whose listed signer the passkey does not derive is not restored.

**Prohibited:** mint a random signer for a passkey-derived member, or reuse
the app-key HKDF label for its signer.

**Required:** derive the signer from the same PRF output under its own label,
and refuse a restoration whose listed signer differs.

Both locally wrapped random app keys and deterministic passkey-derived
keys are current protection modes.

## Onboarding

A keyring is built first. It gains app keys and sync-provider mounts, and its
vaults function on top of that infrastructure. Device onboarding and provider
mounts therefore act on the keyring, never on one vault.

### Create the first vault

1. Protect the device. A fresh installation persists a protected app key
   in a local staging entry with one member, no control log and no vaults.
2. Choose cloud sync or local-only use. Cloud setup reads the provider’s
   inventory before creating a keyring. If the app key already belongs to
   a listed keyring, the user can adopt it. Otherwise the user can ask
   to join and wait for approval. `complete_keyring_join` binds the
   staging entry to the selected keyring. Its grants come from the signed
   log. This path skips first-vault creation.
3. For local-only use or explicit cloud creation, name the first vault
   (default **citadel**). Establish the fresh keyring before registering
   the vault. `name_fresh_keyring` creates the control log with the signed
   keyring name. The vault name belongs to the vault.
4. Generate the vault DEK, wrap it to the keyring’s current app keys,
   and register the vault in the control log with `vault-registered`.
5. Local-only setup keeps the vault open and displays the keyring setup
   checklist on the hub. Cloud setup syncs the keyring and continues to the
   invitation step. A separate keyring created from the workspace can
   still have zero vaults.

**Prohibited:** create a vault from the hub before any keyring exists, then
attach a keyring later; or create a first vault before the keyring is
settled, which makes its key unable to finish joining a keyring it is
already a member of.

**Required:** create the keyring and its key before the first vault, and
settle it first. The vault is registered in that keyring's log from its
genesis.

### Join an installation to a keyring

On a fresh browser, the invite recipient can use one synced passkey in
two ways. Adding a device wraps a fresh random app key with the passkey
and creates a distinct installation signer. Clearing browser storage
loses that key. Restoring a device instead re-derives the member’s app
key and signer. When both match an active member in the signed log,
the member keeps its grants and the device count stays unchanged.
The recipient can also register a new passkey.

1. A keyring member issues a one-time invite.
   - It appends `member-invited` with a fresh invite key and a 24-hour expiry,
     and pushes it to every keyring mount.
   - The enrollment code names the keyring and the mount the joiner can
     reach. It also carries the invite's signing seed and every owned Simple
     vault's DEK at its current key epoch, all under the code's passphrase.
   - Issuing fails when the member cannot open an owned vault.
2. The joining installation decrypts the code inside WASM and connects that
   mount.
   - Personal credential transfer carries the provider credential.
   - A shared grant carries only the target; the joiner signs in itself.
   - The invite key and the DEKs never reach JavaScript.
3. The joiner syncs the keyring log from the mount and finds the invite.
   - It refuses an invite the log does not hold yet, or one past its expiry.
4. A new member appends a self-signed `member-joined-by-invite` and pushes it.
   - The invite key signs the joiner's member keys.
   - Each DEK from the code is wrapped to the joiner's encryption key.
   - The joiner is a member at once. No member approves it.
   - A second join with the same invite loses on every replica.
5. Its keyring card lists every vault the keyring owns.
6. On the first open of each Simple vault, the joiner appends a self-signed
   `join-approved` to that vault's log with the DEK it holds.
   - This uses the existing Simple self-enrolment policy in
     [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md).
   - No member writes into any vault log.

Two cases sit outside these steps:

- A vault registered after the invite went out reaches the joiner through
  `vault-dek-granted`, like any member that joined concurrently with a
  registration.
- A browser that finds the keyring on a provider and cannot open it may
  ask instead of using an invite. It writes `member-join-requested` for a
  fresh app key; a member answers with `member-approved`, carrying every
  vault's DEK, or `member-join-denied`. See
  [Ask to join](provider-keyring-decisions.md#ask-to-join).

**Prohibited:** make the member who issued the invite approve the joiner as
well. The passphrase-protected code already proves the joiner holds the
invite, so a second confirmation adds a round trip and no security.

**Required:** let the invite holder sign itself in, once, with the DEKs the
code carries. The joiner reaches each vault through the keyring.

### Recover a keyring with a recovery passphrase

A recovery passphrase is the keyring's only passphrase backup. Vaults keep
none of their own.

1. A member adds it on **Keys**: a label and a strength, `standard` (four
   words, the default) or `high` (five words).
   - WASM generates a hybrid age identity and an Ed25519 signing key for the
     recovery member. It draws the words from the Orchard Street Long List.
   - The words are shown once. Only after they are typed back does the member
     append `recovery-key-added` with the keys sealed under the words (age
     scrypt, work factor 18) and every vault's current DEK wrapped to it.
   - Several labelled passphrases may coexist.
2. A person who lost every device connects a sync provider and signs in, as a
   shared-grant invite holder does, and lists the keyrings there.
3. They pick a keyring, **Recover with passphrase**, and one of its labelled
   passphrases. The labels come from the log. A Drive card can show the
   keyring's signed readable name before recovery. A historical sealed name
   remains available through authorized recovery.
4. The device's key is chosen and protected as for a join request
   (`begin_keyring_join`, then passkey).
5. WASM checks the typed words against the list, unseals the recovery
   member's keys, opens every Simple vault with its envelopes, and signs
   `member-approved` for the device's fresh app key, device `own`.
   - Wrong words fail closed with a typed error and write nothing.
   - The words, the recovery keys, and the DEKs never reach JavaScript.
6. The join completes as an approved join request does. Each Simple vault
   self-enrolls on its first open; Sentinel vaults are listed as needing their
   ceremony.

The passphrase stays a member, so it can add another device later. The device
list shows which recovery passphrase approved a device. A recovery passphrase
is on no device and never counts toward the keyring's protection.

**Prohibited:** let a recovery member sign anything but `member-approved` for a
new app key on its own device or `member-revoked` of itself.

**Required:** quarantine any other event it signs. Rotating a passphrase means
adding a new one and removing the old one.

### Revoke an installation

1. A member appends `member-revoked` for the app key or recovery passphrase.
   - The keyring always keeps at least one app key.
2. The open vault rotates immediately.
   - Its log records `device-revoked` and an epoch checkpoint.
   - The keyring log records `vault-dek-granted` for the new epoch.
3. Every other owned vault rotates before its next write.
   - Opening a vault compares its signed roster with keyring membership.
   - A vault actor revoked from the keyring is revoked from the vault first.
   - A revoked member that holds the vault's current DEK but is on no vault
     roster, as a recovery passphrase never is, rotates the vault too.
   - The rotation and its keyring rewrap complete before any edit.

Revocation never protects data the revoked installation already decrypted. It
stops that installation from reading anything written afterwards.

**Prohibited:** revoke an app key in the keyring log and let another vault
accept new secrets under its old key epoch.

**Required:** rotate that vault before its next write. The revoked app key
holds no envelope for the new epoch, so it cannot read later secrets.

### Keep Sentinel vaults on their ceremony

Sentinel vault keys are threshold shares, not a DEK the keyring can wrap.
A keyring invite grants a joiner the keyring's Simple vaults only. A Sentinel
vault keeps its participant ceremony in
[sentinel-genesis.md](sentinel-genesis.md).

**Prohibited:** wrap a reconstructed Sentinel key bundle to a joiner during
a keyring invite join.

**Required:** list the Sentinel vault on the joiner's keyring card as needing
its ceremony. Keyring membership never bypasses the threshold.

### Issue keyring enrollment codes

The enrollment code invites an installation into a keyring, not a vault.

- The encrypted payload keeps its published field names for the provider transport,
  `identity: { identity_id, label }`, and
  `invite: { invite_id, signing_seed, vaults: [{ store_id, key_epoch,
  secrets_key, members_key }] }`.
- The provider transport keeps the personal and shared typestates described in
  [auth-providers.md](auth-providers.md#shared-provider-onboarding).
- The outer envelope and its PBKDF2 and AES-GCM parameters are unchanged.
- Only WASM issues and opens codes. JavaScript passes the code and passphrase
  through and receives the label and provider, never the invite.
- Codes issued by earlier builds carry no invite. They are short-lived
  invitations and fail closed as invalid codes; the member issues a new code.

**Prohibited:** keep `vault_name` in the payload so the joiner's keyring card
can show the vault before it joins.

**Required:** name only the keyring. The joiner learns the keyring's vaults
from the control log; the code carries only their DEKs.

### Mount sync providers on the keyring

Provider rows stay in the app-scoped `providers:{app_id}` snapshot, which is
already one local keyring's storage.

- **Remote rows (GitHub, Google Drive, iCloud, local folder, S3)**
  - Are keyring mounts: each replicates the keyring log and every vault the
    keyring owns.
  - Keep every vault in its own namespace, so vaults of other keyrings in
    the same target coexist; another vault's events are never unioned into
    one.
  - Use the namespaced paths in
    [keyring-control-log.md](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#store-the-log-once-per-provider-mount).
- **Browser rows**
  - Hold one vault in this browser's own store.
- **Mount records**
  - The keyring log records each remote row's credential-free target.
  - A joining installation sees recorded mounts it has not connected and
    connects each with its own credential.

**Prohibited:** add a GitHub provider while vault A is open and leave vault B
of the same keyring without replication.

**Required:** add the provider on **Keyring → Sync**. The row replicates the
keyring log and both vaults.

### Recover a keyring from a sync provider

A sync provider keeps keyrings, not vaults. Each remote mount belongs to one
keyring. It replicates that keyring's control log and
the event log of every vault the keyring owns. A browser therefore reaches a
provider's vaults only through their keyring.

- **Ways in:** each keyring a provider lists offers one of two.
  - **Recover it:** a passkey re-derives a member app key, or a
    [recovery passphrase](#recover-a-keyring-with-a-recovery-passphrase)
    approves this device's fresh key.
  - **Ask to join:** a member device approves this device's fresh key.
- **Vaults:** they come with the keyring and open through it.
  - Each Simple vault self-enrolls on its first open.
  - A Sentinel vault keeps [its ceremony](#keep-sentinel-vaults-on-their-ceremony).
- **Never per vault:** a vault is never imported, opened, or recovered from a
  provider on its own. Provider recovery is never a step of creating a vault.
- **Entry points:** **Recover keyring** on the keyrings page and **Recover
  from a sync provider** on first run open the provider restore, titled
  **Recover your keyring**. It lists the provider's keyrings. **New vault**
  only creates a vault.

The [keyring decisions](provider-keyring-decisions.md) record owns each
listed keyring's decisions. The
[provider listing](auth-providers.md#what-the-provider-already-holds) owns
what is read from the provider without a key.

**Prohibited:** offer **Import from sync provider** or **Open an existing
vault** beside **New vault**, or describe provider recovery as restoring,
importing, or opening one vault.

**Required:** **New vault** creates a vault. A provider's vaults reach this
browser when their keyring is recovered or joined.

## Browser extension boundary

The extension is another installation with its own `app_id` and app key.
It is not itself a keyring.
It acts through a selected keyring after the matching app key is enrolled.
The website and the extension are separate apps, each with its own app key
and protection method. The website only ever uses its own app key; it never adopts the
extension's.

## Invariants

- A vault cannot exist without at least one authorizing keyring.
- A vault cannot hold a DEK by itself.
- Keyring owns per-vault DEKs and member envelopes.
- Passkey or local device passphrase protects app key; app key is a member of keyring.
- `app_id` names an installation app key, not a person and not a vault.
- No provider credential grants keyring membership or vault decryption.
- Portable keyring, app-key, DEK, and vault policy belongs in Rust.
  Svelte renders typed state and coordinates browser ceremonies.

## Related records

- [devices-and-access.md](../../../../.cortex/docs/spec/devices-and-access.md)
- [auth-providers.md](auth-providers.md)
- [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md)
- [keyring-control-log.md](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md)
- [vault-session-and-lock.md](vault-session-and-lock.md)
- [browser-extension.md](../../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md)
