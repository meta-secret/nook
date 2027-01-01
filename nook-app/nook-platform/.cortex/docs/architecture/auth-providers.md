# Auth Providers, Sync, and Login UX

## Overview

How Nook persists **replication-provider** credentials, the **login gate**, and
how provider transports relate independently to keyrings and vaults.

> **Canonical model:**
> [keyring-vault-architecture.md](keyring-vault-architecture.md),
> [unified-vault.md](unified-vault.md), and
> [vault-session-and-lock.md](vault-session-and-lock.md).
> Providers are neutral
> **replication targets** mounted independently by keyring control logs and
> vault event logs; they are not keyrings, vaults, or unlock factors.
> Provider **event-log sync** mechanics live in
> [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md); this doc owns credentials, sealing,
> shared provider targets, authorized accounts, login UX, and OAuth origin
> constraints.

**Related:** [Application architecture](../../../../.cortex/docs/architecture/system.md) §4,
[password-manager.md](../../../../.cortex/docs/spec/password-manager.md) §2A,
[secret-store-identity.md](../../../nook-core/.cortex/docs/architecture/secret-store-identity.md).

---

## 1. Goals

- **Login when locked:** Primary app is the secret vault after unlock; **Lock**
  clears the session and returns to the login gate.
- **Remember sync credentials:** GitHub PAT and provider labels persist in
  IndexedDB — no repeated token prompts.
- **Keyring mounts:** Providers are mounted on a keyring. One mount
  replicates the keyring control log and every vault the keyring owns.
  A keyring may mount providers before any vault exists.
- **Separation of concerns:** Provider tokens are storage convenience. Vault keys
  remain vault authorization material; provider credentials are sealed locally
  to an installation-specific device key and never prove keyring membership.

---

## 2. IndexedDB layout (`nook_auth`)

- **Database**
  - **Value:** `nook_auth`
- **Object store**
  - **Value:** `auth`
- **Key**
  - **Value:** `providers:{app_id}` — one snapshot per local app key
- **Value**
  - **Value:** `{ providers: StorageProvider[], activeVaultStoreId }`

The persisted object is a structured-clone JS object (not a JSON string) in the
tagged shape the Rust types serialize. Rust exports its in-memory enums
through Tsify/`$app-wasm`.
`AuthProvidersSnapshot::try_from` decodes the stored value. An absent record
yields an empty snapshot. The decoder rejects unrecognized shapes.
There is no singleton record, rollback projection, or schema marker.

The web layer **re-exports** the semantic types. It does **not** hand-author
mirror interfaces.

Document the admission policy for each changed shape. Add a migration only
for an explicitly supported transition. A domain-type refactor alone never
authorizes a wire format change.

- **Current format only.** Reject obsolete provider snapshots without
  converting them.
  - **What changed shape:** the stored row (a common part plus one nested
    `provider` field), the save and active-credential requests, the stored
    `nook_auth` snapshot, the extension pairing manifest digest, and the
    personal-OAuth invite payload. That payload drops `refresh` and
    `remote_file` and carries a typed target: a Drive `folder_id` or an
    iCloud `share_target`.
  - A stored snapshot, request, digest, or invite code in an earlier shape is
    rejected like any other unrecognized shape. Rows are decoded with
    `deny_unknown_fields`, so a row that mixes providers or lacks its
    provider's required field fails to decode.
  - Local data from earlier development builds is created again.

### Rows and vaults

- **Remote rows** (`github`, `oauth-file`, `local-folder`, `s3`) are keyring
  mounts. Each replicates the keyring control log and every vault the keyring
  owns, each in its own namespace. Their `storeId` is `unscoped`.
- **Browser rows** (`local`) hold one vault in this browser's own store and are
  scoped to that vault's `storeId`.

### Wire fields (`StorageProvider`, camelCase)

A row holds what every provider has plus one nested `provider` field. The
`provider` field is a serde enum tagged by `type`, and each variant carries
exactly its own required fields and secrets. The row does not flatten the
variant, and no field is present on a row that does not use it.

- **`id`, `label`, `createdAt`**
  - **Notes:** Row identity, display label, and creation time
- **`storeId`**
  - **Notes:** The vault a browser row holds (`store_{token}`); `unscoped` for
    keyring mounts. See [secret-store-identity.md](../../../nook-core/.cortex/docs/architecture/secret-store-identity.md)
- **`syncCheckpoint`**
  - **Notes:** Sync bookkeeping
- **`provider`**
  - **Notes:** The provider and its settings, tagged by `type`: `local` \|
    `local-folder` \| `github` \| `oauth-file` \| `s3`. The variants follow

### Wire fields (`provider` by `type`)

- **`local`**
  - **Notes:** No fields. It holds this browser's own vault
- **`local-folder`**
  - **Notes:** `directoryName` and `handleId`, the File System Access
    directory handle's metadata
- **`github`**
  - **Notes:** `repository` is `defaultRepository` or
    `repository` with a name. `token` is the PAT, sealed at rest
- **`oauth-file`**
  - **Notes:** Tagged again by `preset`: `google-drive` or `icloud`. See below
- **`s3`**
  - **Notes:** The S3-compatible location and this app's key. See below

### Wire fields (`oauth-file`)

- **`preset: google-drive`**
  - **Notes:** `authorization`, `account`, and `folderId`
- **`authorization.accessToken`**
  - **Notes:** Sealed at rest
- **`authorization.expiresAt`**
  - **Notes:** When the access token stops working. Rust decides whether
    it is current or due for renewal. No refresh token is stored: a due token
    is renewed by the silent Google sign-in
- **`folderId`**
  - **Notes:** The account's Google Drive Nook root. A saved row always holds
    one
- **`preset: icloud`**
  - **Notes:** `webAuthToken`, `account`, and `shareTarget`
- **`webAuthToken`**
  - **Notes:** The CloudKit web-auth token, sealed at rest
- **`shareTarget`**
  - **Notes:** The `icloud-share-v1:` reference, credential-free CloudKit routing
- **`account`**
  - **Notes:** `unknown`, or `email` with the signed-in account's address

No `oauth-file` field names a file. The iCloud detail line shows the display
constant `nook-events`.

### Wire fields (`s3`)

- **`endpoint`, `region`, `bucket`**
  - **Notes:** The location. The endpoint is an origin, see the
    [endpoint rule](#s3-compatible-storage). The region signs requests, and
    the keyring log's mount record leaves it out
- **`keyPrefix`**
  - **Notes:** Where the objects start in the bucket, in one of two states.
    `bucketRoot` keeps them at the root. `prefix` carries the path as
    segments joined by `/`, with no slash around them and no empty, `.`, or
    `..` segment. The setup form's text is trimmed and its surrounding
    slashes dropped, and text with no segment left is `bucketRoot`. An empty
    string is never stored: it fails to decode
- **`accessKeyId`**
  - **Notes:** Names this app's key. It is not secret, so the row detail line
    shows it
- **`secretAccessKey`**
  - **Notes:** Sealed at rest, like `token`
- **`spareKeys`**
  - **Notes:** Keys saved for invites, each an `accessKeyId` and a
    `secretAccessKey`. An empty list is a real state. Every spare secret is
    sealed at rest and walked by the row's secret list, so the sealing and the
    sealed-credential checks cover it. A storage connection signs with the
    row's own key and carries no spare. The Sync page adds and removes spares;
    a key the row saves already is refused

### Rows are complete; drafts carry the gaps

A saved row is complete. It cannot hold a placeholder for a missing token, a
Drive folder, a share target, or an S3 location, because each variant requires
them. A row that lacks one fails to decode.

Setup state lives in the provider draft, which is tagged by the same `type`.
A draft carries what the user has entered so far, and its credentials are
`Ready` or `Required` with a typed gap:

- `LocalFolder`: no directory is chosen;
- `GithubToken`: no token is entered;
- `OAuthSignIn`: the browser is not signed in;
- `SharedTarget`: a signed-in Drive or iCloud draft has no folder or share;
- `S3Connection`: the form is not validated.

A draft with a gap cannot connect or save. Its staged connection reports
`Incomplete` with the gap, and Rust picks the translation key. Saving turns a
complete draft into a complete row.

### Ownership

**Persistence + credential crypto live in Rust/WASM.** Snapshot shaping and
sealing are unit-tested in core; IndexedDB I/O and the load pipeline live in
wasm; the web shim is adapters + i18n only.

**Core domain and policy**

- **Snapshot decoding and provider selection**
  - `AuthProvidersSnapshot::try_from`, `AuthProvidersSnapshot::ensure_local_row`
    and `DuplicateProviderSelection::find`
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/sync_provider_store/`
- **Provider-save policy**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/sync_provider_store/save.rs`
- **Seal/open credential fields with device identity**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/sync_provider_credentials.rs`
- **Authorized-account list, invite, and joiner rules**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/authorized_accounts.rs`
- **Provider variants (the row's `provider` field)**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/sync_provider_store/provider.rs`
    and `provider/`
- **S3 connection, setup-form validation, and location rules**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/validation/provider_configuration/s3.rs`
- **S3 protocol without I/O: object keys, signing, requests, and answers**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/s3_protocol/`

**WASM storage and manager APIs**

- **`nook_auth` IndexedDB I/O (rexie) and load pipeline**
  - **Home:** `nook-app/nook-platform/nook-wasm/src/storage/auth_providers.rs`
- **Send S3 requests and list an S3 location**
  - **Home:** `nook-app/nook-platform/nook-wasm/src/storage/s3.rs` and
    `s3/vault_listing.rs`, with typed exports in
    `nook-app/nook-platform/nook-wasm/src/public_api/s3_provider.rs`
- **Manager APIs (`load_auth_providers_snapshot`, `load_auth_providers_with_local_row`, `save_auth_providers_snapshot`)**
  - **Home:** `NookVaultManager` methods in `nook-app/nook-platform/nook-wasm/src/vault_api.rs`
- **Delete the auth-provider database with `delete_auth_providers_db`**
  - **Home:** WASM binding + thin TypeScript wrapper
- **Find duplicate sync providers with `find_duplicate_sync_provider`**
  - **Home:** WASM binding + thin TypeScript wrapper
- **Ensure the local provider row with `ensure_local_provider_row`**
  - **Home:** WASM binding + thin TypeScript wrapper
- **Seal providers with `seal_auth_providers_for_device_public_key`**
  - **Home:** WASM binding + thin TypeScript wrapper
- **Create or connect the Drive Nook root and manage authorized accounts**
  - **Home:** `nook-app/nook-platform/nook-wasm/src/public_api/authorized_accounts.rs`,
    wrapped by [`vault/authorized-accounts.ts`](../../../../nook-web/nook-web-shared/src/vault-app/lib/vault/authorized-accounts.ts)
- **List and classify the vaults a provider holds**
  - **Home:** `nook-app/nook-platform/nook-core/src/sync/provider_vault_listing.rs`,
    exported by `nook-app/nook-platform/nook-wasm/src/public_api/provider_vault_listing.rs`
    and read by [`vault/first-run.ts`](../../../../nook-web/nook-web-shared/src/vault-app/lib/vault/first-run.ts)

**Enrollment and web presentation**

- **Personal and shared `EnrollmentProvider` payloads**
  - **Home:** `nook-app/nook-platform/nook-auth2/src/auth/enrollment.rs` (re-exported via `nook-core`)
- **Type re-exports, i18n presentation, wasm wrappers**
  - **Home:** [`auth/providers.ts`](../../../../nook-web/nook-web-shared/src/vault-app/lib/auth/providers.ts)
- **Browser persistence and Svelte state**
  - **Home:** `vault/providers.svelte.ts` under `nook-web-shared`

The provider-save policy owns:

- provider construction;
- duplicate handling;
- vault scoping;
- local-provider row seeding; and
- OAuth configuration merging.

TypeScript handles browser integration.

- It supplies generated IDs and timestamps.
- It renders the translated message Rust selects for a failure.
- It passes the resulting snapshot to WASM for persistence.

**Credential protection**

- **Credential storage:** Seal secret fields at rest with the device key.
  - Secret fields are `provider.token`,
    `provider.authorization.accessToken`, `provider.webAuthToken`, and
    `provider.secretAccessKey`. Each uses one secret text type, and one walk
    over the row's variant lists them.
  - Seal them inside `save_auth_providers` / `seal_provider_credentials` and
    unseal them inside the `load_auth_providers` pipeline.
  - Keep non-secret labels, repositories, and timestamps plaintext.
  - Keep crypto out of TypeScript. See [architecture/packages.md](../../../../.cortex/docs/architecture/packages.md).
- **Current storage mapping:** Existing code names the device key a “device
  identity.” Do not mint another key for provider storage.
  - Reuse the selected app's hybrid age key from the local key store.
  - This is the same identity that unwraps `auth:` envelopes.
  - Authorize it with the app's passkey.
  - Seal to the device's public key with age self-recipient
    `AppKey::seal_utf8`.
  - Unseal with the in-memory device secret through
    `AppKey::open_utf8`.
  - For locked imports, check the complete age envelope for every
    credential. An armor marker alone is insufficient. Structural checks
    cannot prove the recipient or authenticity. Require successful
    decryption with the intended app key before using a credential.
- **Extension pairing:** `seal_auth_providers_for_device_public_key` can seal a
  snapshot for another device's public key without writing IndexedDB.
  - Use it when staging credentials for the browser extension.
  - It seals an S3 row's `provider.secretAccessKey` like any other credential
    field.
- **Plaintext rows:** Reject stored **plaintext** provider rows instead of
  loading them.
  - This fail-closed boundary prevents an unsealed credential from remaining
    usable or appearing to be trusted encrypted state.
  - An S3 row whose secret access key is not sealed is such a row.
  - Require users to re-enter the credential so the normal save path persists
    it sealed.
- **Provider switch:** Changing the active saved provider calls
  `reset_vault_session` in WASM, so no previous provider's in-memory session
  survives the switch.

### Provider failures

The [provider failure model](../../../nook-core/src/errors/failure/provider.rs)
identifies the request that failed. A rejected HTTP response carries its
status and meaning. A transport failure has no HTTP answer. A malformed
response remains distinct from a protocol violation.

Rust selects the message for a credential refusal by provider.

- **Google Drive `401`**
  - The message key is `auth_storage.google_drive_sign_in_expired`.
- **GitHub `401`**
  - The message key is `auth_storage.github_token_rejected`.
- **S3 `403`**
  - The message key is `errors.s3_key_access_denied`.

The [vault bridge](../spec/rust-wasm.md#vault-failures) preserves the
request even when several requests share a message. For example, only
`201` confirms GitHub repository creation. A `422` response leaves the
repository unverified and records a `RepositoryCreate` failure.

### Google Drive Nook root

Every Google Drive provider is shared. Each Google account holds one
app-owned Nook root folder in My Drive, always named `meta-secret-nook`
(`NOOK_PROVIDER_ROOT_NAME` in `nook-core`). Inside it, each keyring has a
folder holding its log in `log` and each vault it filed in a `{store_id}`
subfolder, independently of vault replication or membership. See
[the keyring control log](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#store-the-log-once-per-provider-mount).
Replication writes stay within app-created files below the Nook root.
Only [private Drive invitations](#private-drive-invitations) write files
outside that folder.

- **Scopes:** Sign-in and silent refresh request only the non-sensitive
  `drive.file` scope. It opens, creates, and shares the Nook root and
  reads and writes the event files this app created for the account.
- **Cross-account reads:** Drive authorizes `drive.file` per user, so an
  account cannot read event files another account created. The restricted
  `drive.readonly` scope is requested incrementally, from the user's click,
  only when it is needed: a joiner accepting an onboarding link, and the
  owner authorizing another account. The owner's provider keeps the token
  that grant returns.
- **Earlier grants:** A new provider sign-in sends
  `include_granted_scopes: false`. Otherwise an account that once granted
  `drive.readonly` folds that restricted grant back into the consent and
  sees the unverified-app warning again. Silent refresh and the shared
  requests send `true`, so a `drive.file` refresh still covers
  `drive.readonly` once the account granted it, without another consent
  screen.
- **Verification:** Until Google verifies Nook, consenting to
  `drive.readonly` shows the "Google hasn't verified this app" warning. The
  single-account path never shows it.

- **Target:** The row persists the root's stable Drive ID in `folderId`.
  Its connect reference is `shared:{folderId}`.
- **Setup:** The wizard has no folder-name field. Setup step 2 connects the
  root with `connect_google_drive_vault_folder`. It looks up the account's
  owned, untrashed My Drive root folders named `meta-secret-nook`. With
  `drive.file` alone, Drive reports only folders Nook created.
  - No match creates the root. A new root is shared with no other account.
  - One match reuses that root. Sync keeps its encrypted events: event
    writes add content-addressed files only when absent, and the setup wizard
    tells the user it found the existing root.
  - Several matches exist only when the user duplicated the root by hand.
    They fail with `GoogleDriveVaultFolderAmbiguous` rather than guessing,
    and the translated error shows in the open step. Rust
    `DriveVaultFolderLookup` owns this decision.
  - Folders with any other name, such as the per-connect `nook-events`
    folders of earlier builds, are ignored. Nothing migrates them.
- **Draft gap:** A signed-in Drive draft without a folder is not connectable.
  Its staged connection reports `Incomplete` with the `SharedTarget` gap.
  A saved row always holds its folder.
- **Credentials:** Each authorized account saves a separate OAuth token for
  its own Google account. Tokens never move between accounts.

**Prohibited:** keep a Drive provider's events in the hidden `appDataFolder`
under a `drive.appdata` token because no other account needs them yet.

**Required:** create or connect the Nook root before the provider syncs.
The root's Drive permissions decide which accounts can reach it.

### What the provider already holds

After sign-in, step 2 shows what the account's Nook root holds before
anything is written. `list_google_drive_vaults` looks the root up without
creating it. Rust lists its vault namespaces from Drive metadata, as
[the vault event log](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#provider-vault-listing)
describes. Rust verifies each signed control log before reading its keyring
name, site hints, device count and registered vaults. Vault names stay
encrypted at the provider.

Rust `provider_keyring_choices` combines the listing with passkey checks
from the page. Each `ProviderKeyringChoice` carries the keyring's standing,
allowed decisions, and read-only details. The
[keyring decisions](provider-keyring-decisions.md) record owns the rules
and operations behind each decision.

Each Drive keyring card shows these details.

- **Keyring name and ID.** Three BIP39 words derived from its ID
  (`KeyringWords`) identify the keyring. A readable name from the verified
  log appears alongside those words before a passkey check in both
  recovery and setup. The words identify an unfamiliar keyring whose log
  has only a sealed name or no name.
- **Site.** The log’s genesis gives the creation time. Display the
  [signed site hints](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#site-hints-on-keyring-events)
  when recorded. They never select a WebAuthn relying party or start
  authentication.
- **Standing.** On the recovery screen, the tag reports how the keyring can
  open or where its join request stands. In setup, it reports this
  browser's membership or join status.
- **Devices.** Initial discovery withholds individual device rows.
  An absent control log leaves the count unknown. After a passkey check
  proves active membership, the picker can show the founder and one row
  per active device. Apps sharing a device contribute one row. The
  founder’s reported platform requires a matching decryption key.
- **Vaults.** The verified log supplies one row per currently registered
  vault, including a vault whose namespace has yet to replicate to this
  provider. If the control log is absent, the card can show the namespaces
  observed under that keyring. Each row shows the vault's full store ID
  alongside its name when available. A recorded site belongs to the
  vault’s registration in that keyring. Once the passkey check proves
  membership, show the registration time, signing app and reported
  platform where available.

The local keyring directory and vault registry can supply names this
browser already knows. An explicit passkey check uses the signed-in
Drive source for details that require authenticated access.
A historical sealed keyring name requires its member key. A vault name
requires access to its encrypted metadata. The read-only check keeps its
results in memory for the current Drive listing. Opening a vault alone
does not establish keyring membership.

The picker receives typed Rust/WASM details from the verified records.
Mounted replication carries the
[signed keyring name](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#readable-keyring-names-in-the-signed-log).
Anyone with access to a sync folder can read the keyring's current signed
name and previous readable names in its event history. This also applies
to signed member labels and public app IDs even when the picker hides
them. Nook no longer publishes an automatic device name for an unnamed
installation. Explicit member renames remain public.

The Drive wizard runs each keyring action when pressed.

- **Keyring in use.** The card carries the
  [setup action](provider-keyring-decisions.md#setup-action) Rust allows.
  A member can continue, a nonmember can request to join, or a pending
  request can be checked again. **Create a new keyring** below the list
  saves the keyring in use on the provider as a new one and connects.
- **No keyring in use.** The card offers the permitted ways to open,
  recover, or join the keyring. The passkey check reveals details without
  adding the keyring.

### Create a keyring from an empty Drive listing

Initial recovery offers **Create a keyring** after the local keyring
directory has loaded and the browser has no local keyring or vault. The
current signed-in Drive listing must succeed. It must find either no Nook
root or a Nook root with no keyrings or vaults.

1. Choose **Create a keyring** to enter first-run setup. Carry the same
   signed-in Drive draft in memory. The listing is read-only, and the
   button only switches workflows.
2. Complete the website's usual passkey setup.
   Continue to naming and first-vault creation through the regular setup.
3. Use the signed-in draft to connect Drive and save it as the keyring's
   sync provider. The normal connection step owns any Drive folder or
   log writes.

A failed listing or an open failure reports its error. A nonempty listing
offers the applicable recovery actions for the keyrings it found.

### Check access

The Check access page answers the same question outside any setup flow, and
before a keyring is unlocked: the header, the first-run screen, and the
unlock screen link to it, and so does Manage → Sync providers.

- **Sources:** this browser's keyrings and vaults, a Google Drive account
  (signed in for this page only), or a local folder.
  - Once unlocked, the connected sync provider (iCloud, GitHub, Drive, S3, or
    folder) is a source too. It is read with the session's own credentials.
  - A `NookProviderSource` also names an S3 location, which setup and recovery
    read. The page offers no S3 source of its own, because a connected S3
    provider is the connected sync provider.
- **Checks:** one passkey at a time (`check_passkey_access`, and the
  manager's `check_passkey_access_from` for a `NookProviderSource`). Each
  adds a numbered column to a grid whose rows are the keyrings, each
  listing the vaults it keeps. A cell says whether the passkey opens the
  keyring.
- **One live action:** a source that still needs a sign-in or a folder keeps
  Check disabled until it is ready.

Rust `ProviderVaultListingRequest` still decides, for each listed vault, how
this device can open it (`ProviderVaultAccess`). The keyring standing
folds those accesses in: a vault that syncs makes its keyring open here,
and a vault another keyring here holds makes it open from there.

### iCloud share target

Every iCloud provider is shared. It syncs under one CloudKit share. Setup
either creates a custom record zone with a shareable root record in the
owner's private database or accepts an existing share.

- **Target:** `shareTarget` stores an `icloud-share-v1:` reference with
  the routing role, zone name, zone owner record name, root record name, and
  short GUID.
- **Routing:** The owner reaches the zone through its private database. Each
  participant reaches the same hierarchy through its shared database after
  accepting the share. Every event record is a child of the share root.
- **Draft gap:** A signed-in iCloud draft without a share target is not
  connectable, as for Drive. A saved row always holds its share target.
- **Credentials:** The target never contains the owner's CloudKit web-auth
  token. Each account signs into Apple and accepts the share with its own
  account before sync.
- **Setup:** The wizard has no name field; the share is titled
  `meta-secret-nook`, like every account's root. Creating a share still
  adds a new custom zone on each owner setup.
- **Not yet one root per account:** Finding an existing Nook zone needs a
  CloudKit zone and share lookup that cannot be verified without Apple
  sign-in, so it remains future work. The same per-namespace layout already
  keeps vaults apart inside one share.

### Authorized accounts

The provider's own sharing state is the authorized-account list. Nook keeps no
second copy of it in `nook_auth`, the keyring log, or a vault log.

- **Google Drive:** The list contains the Nook root's individual `user`
  permissions. Domain, group, link, and deleted permissions name no account a
  device can use, so the list omits them.
- **iCloud:** The list contains the share participants that CloudKit names by
  email. Accepted participants are active. `INVITED` and `PENDING`
  participants are shown as invited.
- **Known limitation:** Sharing stays at the root. An authorized account can
  see the encrypted files and listing metadata of every vault in the root,
  not only the vaults it was invited to use. It still cannot decrypt a vault
  without that vault's key. Per-vault sharing of namespace subfolders is
  follow-up work.

Rust `AuthorizedAccountList` owns the account rules:

- It orders the owner first, then by email, and removes case-insensitive
  duplicates.
- An addition already on the list fails with `AuthorizedAccountExists`.
- Removing the owner fails with `AuthorizedAccountOwner`.
- An invite names an account on the list. Others fail with
  `AuthorizedAccountMissing`. A reader fails with `AuthorizedAccountReadOnly`,
  because a device syncs by writing events.
- `JoinerAccountCheck` requires the joining device's signed-in account to match
  the invited account case-insensitively. A different account fails with
  `JoinerAccountMismatch`.
- `AuthorizedAccountEmail` validates the address again when it is deserialized
  at the web boundary.

Each provider manages its list through its own sharing API:

- **Drive management:** WASM `list_google_drive_authorized_accounts` reads the
  folder permissions. `add_google_drive_authorized_account` calls
  `permissions.create` with the writer role, and
  `remove_google_drive_authorized_account` calls `permissions.delete`. Each
  change is checked against the current list in Rust and returns the
  refreshed list.
- **iCloud management:** TypeScript reads participants with CloudKit JS
  `fetchRecords`: the root record, then its share record. Rust
  `icloud_authorized_accounts` projects them into the list. CloudKit JS cannot
  invite an account by email, so adding or removing a participant opens
  Apple's sharing sheet (`shareWithUI`).
- **Presentation:** The setup wizard has no storage-mode toggle. After step 2
  creates or connects the target, it shows the Authorized accounts panel.
  **Keyring → Sync** shows an Authorized accounts toggle for each Drive and
  iCloud provider.

**Share with someone** can also authorize another Google account.
Before changing permissions or issuing a code, confirm both consequences
for the chosen email address.

- The account can write to the entire `meta-secret-nook` root. This
  includes encrypted files for other keyrings.
- Redeeming the code joins the selected keyring. The recipient gains
  access to all its Simple vaults. Sentinel retains its separate ceremony.

For a new account, grant writer access first. Require a writable account
on the refreshed list before issuing the code. An existing writer needs
no duplicate grant. A typed address alone never proves access.
The Drive permission persists independently of invitation expiry.

### Private Drive invitations

**Add my device** uses the signed-in Google account without changing
folder permissions. Store `nook-device-invite.txt` directly in My Drive,
outside the shared Nook root. Use the existing `drive.file` scope.
No email delivery or Gmail access is involved.

- **Format.** Set the Drive app property `nookDeviceInvite` to `1`.
  Store the encrypted [enrollment code](keyring-vault-architecture.md#issue-keyring-enrollment-codes)
  as text. Limit the file to 1 MiB.
- **Replacement.** Keep one current invitation per account. Create a file
  with a new Drive ID. Verify that it is private before trashing the
  previous file by its original ID. Never reuse a file ID. Replacing the
  file does not revoke previously copied codes.
- **Account filter.** Rust sets `entry_id` to the hexadecimal SHA-256
  digest of the RFC 3339 issuance timestamp, a newline and the trimmed,
  ASCII-lowercased email. Anyone can test guesses against this digest.
  It filters candidates without proving account ownership.
- **Protection.** For each new private Drive invitation, draw five words
  independently and uniformly from the 17,576 words in Orchard Street Long.
  Join them with hyphens. Keep the passphrase off Drive. Never log the
  passphrase or code.
- **Offline guessing.** Five words provide about 70.5 bits of entropy,
  down from about 141 bits for ten words. The enrollment code still uses
  PBKDF2-HMAC-SHA256 with 210,000 iterations. The 24-hour expiry limits
  admission to the keyring. Anyone who captures the ciphertext can keep
  testing guesses offline after expiry.
- **Discovery.** Only an explicit Google sign-in or connection action
  starts a lookup. Check only the newest matching file by creation time,
  including trashed files. A trashed result means no current invitation.
  Never reopen an older file. Reject shared files or files owned by
  another account. Reject future timestamps or invitations
  outside the 24-hour window. End the lookup without polling or scheduling
  authentication during ordinary browsing.
- **Admission.** Verify the signed-in Google account against the decrypted
  grant. Require passkey protection on the receiving device. After a
  successful join, read the newest file again. Trash that file by ID
  only if its code matches the redeemed code. The signed keyring log
  enforces single use even if a copy survives.
- **Compatibility.** Continue accepting ten-word passphrases for earlier
  private invitations. Manual invitations and recovery phrases keep their
  existing rules. Existing provider snapshots, keyring logs and vaults
  need no migration. An account without this file has no private invitation
  to discover.

### Shared-provider onboarding

This section documents the keyring enrollment wire. A code invites an
installation into a keyring through one mount. Keyring approval then grants
every owned vault, as
[keyring-vault-architecture.md](keyring-vault-architecture.md#join-an-installation-to-a-keyring)
describes.

The same credential-free provider-target rule applies to both keyring-control
and vault event-log replication. The payload names `identity` instead of a
vault. Earlier vault-named codes fail closed as invalid codes.

**Provider target handoff**

- Google Drive and iCloud device invites are always `SharedProviderGrant`
  payloads, whatever the vault's `replication_type`.
- The payload carries the shared target, either the Drive `folderId` or the
  `icloud-share-v1:` reference. It also carries `joiner_identity`: the
  authorized account picked from the provider's list.
- Issuing an invite grants no access. The named account must already be on
  the list with write access.
- Codes never carry the owner's OAuth access token or CloudKit web-auth
  token.
- **Drive joiner:** The joining browser signs into Google with `login_hint`
  set to the invited account. `verify_joiner_account` requires the signed-in
  email to match, or the join fails with `JoinerAccountMismatch`. Folder access
  itself comes from the folder's Drive permissions. The joiner saves its own
  token with the invite's folder.
- **iCloud joiner:** The joining browser signs into Apple and accepts the
  share. Acceptance is the access gate. The joiner saves the participant-role
  share target.
- Onboarding must not create a replacement folder or share, or transfer owner
  credentials.
- **Companion handoff:** The only credential-bearing OAuth payload is the
  same-browser extension companion handoff: `EnrollmentAudience::Personal` in
  a vault whose `replication_type` is `personal`. Its payload is the row's
  own `oauth-file` data: this browser's sign-in and a typed target, the Drive
  `folder_id` or the iCloud `share_target`. It has no refresh token and no
  `remote_file` field.
- GitHub, S3, local, and local-folder invites still follow the vault's
  `replication_type`.

**Several providers and key choices**

- An invite carries a non-empty list, `providers`, in the inviter's order.
  An empty list fails to decode.
- A GitHub invite's `token` is `included` with its `pat`, or
  `joiner_provides`.
- An S3 invite carries its `location` (endpoint, region, bucket, and key
  prefix) and a `key`: `included` with this device's key or one saved spare,
  or `joiner_provides`.
- A key left to the joiner projects to `S3Draft::AwaitingKey` or
  `GithubDraftToken::AwaitingToken`, which the join screen completes.
- The joiner joins through a provider it has a key for and saves every
  provider whose key it has.
- The wire changed directly: no released code needs to read back.

**Rust enrollment payloads**

In `nook-auth2`, each `EnrollmentProvider` variant carries a distinct payload.
After decryption, `nook-core` derives the joiner's `OnboardingType` from the
variant.

- **`EnrollmentProvider::PersonalCredentialTransfer`**
  - `PersonalEnrollmentProvider` can hold local, GitHub or S3 data.
  - Only the same-browser companion handoff can include OAuth credentials.
- **`EnrollmentProvider::SharedProviderGrant`**
  - `SharedEnrollmentProvider` can hold only a Google Drive folder target
    or an iCloud share target.
  - Each target requires a `joiner_identity`.

The encrypted wire payload records the onboarding type beside its correspondingly
typed provider data. A shared wire tag paired with a personal OAuth payload
fails deserialization. A shared
iCloud grant without a plausible `joiner_identity` or an `icloud-share-v1:`
target fails validation as a malformed shared-provider grant.

Shared-target types have no PAT or OAuth access-token fields or constructors. The credential-free rule is enforced by Rust construction and
deserialization rather than a TypeScript convention or a late runtime branch.

### Local-folder provider availability

Local backup uses the browser File System Access directory API
(`showDirectoryPicker`) and persisted structured-clone directory handles. The
provider picker must gate this option with `is_local_folder_backup_supported()` and
show it as unavailable when the browser cannot grant writable folder access; do
not let unsupported browsers enter setup and surface the lower-level
WASM/database error.

### S3-compatible storage

An S3 provider syncs the keyring log and every vault the keyring owns to one
bucket of an S3-compatible service. Its row is a keyring mount, and its
`storeId` is `unscoped`. The mount record in the keyring log holds the
endpoint, bucket, and key prefix, and never a key or a region. The
[vault event log](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#s3-objects-and-create-only-writes)
defines object keys, immutable writes and conditional manifest updates.

- **Location:** the endpoint, bucket, and key prefix identify one mount,
  whatever key or region a row signs with. A second row for the same location
  is a duplicate.
  - The label is `S3 · bucket[/prefix]`. The detail line is
    `host[:port] · accessKeyId`. Neither names the secret.
  - The vault cache and sync outbox use the location. The S3 segment
    cache and rollback checks also distinguish region and access key ID.
- **Validation:** Rust validates the form in one call,
  `validate_s3_connection_draft`. It reports every wrong field once, in form
  order, with an `errors.validation.s3_*` translation key. The web renders the
  result and adds no rule.
- **Endpoint rule:** HTTPS is required. Plain HTTP is accepted only for the
  loopback hosts `localhost`, `127.0.0.1`, and `[::1]`, which the local
  development server uses.
  - The endpoint is an origin: no credentials, path, query, or fragment.
  - The production CSP is unchanged. Its `connect-src 'self' https:` admits
    HTTPS endpoints.
  - Loopback HTTP works only where no CSP applies. Vite's dev, preview, and e2e
    servers send none, and the extension pages set no `connect-src`.
- **Signing:** Rust signs each request with AWS Signature Version 4 in the
  `Authorization` header, through the `aws-sigv4` crate. The URLs are
  path-style, the body's real SHA-256 is signed, and the browser clock supplies
  the time. `nook-wasm` sends the request unchanged.
  - Rust uses the secret for signing and for an in-memory fingerprint
    that invalidates the publisher listing on credential changes. The
    secret appears in no URL, header, log line, error or `Debug` output.
    The logger drops the signer’s `aws_sigv4` trace events at every level.
  - Each rejected request retains its operation and HTTP status.
    An error body is never read, because its message can name keys.

**Prohibited:** presign each request as a query string so the browser can fetch
a plain URL.

**Required:** sign in the `Authorization` header. A presigned URL carries the
access key ID and a replayable signature in every URL, where logs and error
reports copy it.

- **Keys:** each app signs with its own key. Nook copies a key in two cases
  only.
  - **Extension staging:** `seal_auth_providers_for_device_public_key` seals the
    web vault's S3 row to the extension's key, and the extension opens its
    vault with it.
  - **Invite code:** a device invite carries the inviter's connection and key
    inside its passphrase-encrypted code, as it carries a GitHub token.
- **Refused key.** S3 can return `403` for an unknown key, a wrong secret
  or a missing permission. The status alone cannot distinguish those cases.
  The web shows the translated refusal beside the action that failed.

### S3 setup and invites

Setup connects a location with this app's own key. An invite brings the
inviter's connection and key instead.

- **Provider picker:** an **S3-compatible storage** option beside GitHub on the
  Sync page, the login gate, and the recovery screen. A vault with shared
  replication disables it, as for GitHub.
- **First run:** the Sync step keeps the Google Drive sign-in as its lead. S3 is
  a quiet second row that opens the connection form.
  - **Connect** validates the form. `list_s3_vaults` then reads the location
    with this app's key, before anything is saved.
  - Rust lists the keyrings there, as for Drive, and decides each card's one
    [setup action](provider-keyring-decisions.md#setup-action).
  - An empty location leads with **Create a new keyring**.
  - A second app with a key of its own sees a keyring it is no member of as
    **Request to join**. A device of the keyring approves the request, and
    **Check again** on the Join step finishes joining.
- **Sync page and login wizard:** one step, **Connect & sync**, with no keyring
  list. On the recovery screen, the recovery list follows the connection, as
  for GitHub.
- **Invite:** a `PersonalCredentialTransfer` payload built from the inviter's
  row. It needs a vault with personal replication and a row whose secret is
  open.
  - Rust validates a decrypted code again with the setup form's rules, so a code
    cannot add a plain-HTTP remote endpoint.
  - The joiner joins through that connection, then saves it as a row, which
    seals its secret.
  - A shared-provider grant never carries S3. Sentinel onboarding refuses an S3
    row.
- **Development and e2e:** the host-native loop and Playwright start a pinned
  local S3 server on `http://127.0.0.1:8333` with test-only keys, as the
  [extension README](../../../../nook-web/nook-web-extension/README.md)
  describes.

### S3 administrator note

Give each app its own access key. Scope its permissions to the configured
prefix and the operations it needs.

- **Scope.** Grant `s3:ListBucket` for the paths under
  `[prefix/]meta-secret-nook/` and `s3:GetObject` and `s3:PutObject` for
  the [vault placement claims](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#s3-vault-placement),
  events, segments and manifests there. Deleting a vault everywhere also
  requires `s3:DeleteObject` on those objects.
- **Conditional requests.** The service must return quoted ETags in
  `ListObjectsV2` and enforce `If-Match` on manifest reads, updates and
  deletes, and on placement claim reads and deletes during removal.
  It must reject a create with `If-None-Match: *` when the object exists.
  A service that ignores these conditions can lose concurrent writes.
- **CORS:** a web vault sends every request cross-origin, and the
  `Authorization` header forces a preflight.
  - Allow the exact origin of each web vault that connects, with no wildcard.
  - The local dev and e2e server also lists the extension's
    `chrome-extension://{extension id}` origin. An administrator may need to
    add that origin for the extension.
  - Allow the methods `GET`, `PUT`, and `DELETE`.
  - Allow the request headers `authorization`, `x-amz-content-sha256`,
    `x-amz-date`, `if-match` and `if-none-match`.
  - Send CORS headers on `403`, `404`, `409` and `412` responses so the
    browser can distinguish access failures from concurrent writes.
  - Nook reads ETags from the listing XML. The browser needs no access
    to the `ETag` response header.

An AWS-style policy for one app's key follows the IAM policy grammar. Nook's
tests have not exercised it against AWS.

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": "s3:ListBucket",
      "Resource": "arn:aws:s3:::BUCKET",
      "Condition": { "StringLike": { "s3:prefix": "PREFIX/*" } }
    },
    {
      "Effect": "Allow",
      "Action": ["s3:GetObject", "s3:PutObject", "s3:DeleteObject"],
      "Resource": "arn:aws:s3:::BUCKET/PREFIX/*"
    }
  ]
}
```

SeaweedFS scopes an action with the `Action:bucket/prefix/*` form; the local
server's test-only identities in
`nook-web/nook-web-extension/scripts/local-s3-identities.json` show it.

---

## 3. UI states

```mermaid
stateDiagram-v2
  [*] --> Loading: app init
  Loading --> LoginGate: local vault exists
  LoginGate --> DeviceProtectionGate: device-key unlock
  DeviceProtectionGate --> LoginGate: device identity authorized
  LoginGate --> Vault: unlock / create / connect success
  Vault --> LoginGate: Lock (header)
  Vault --> Settings: bottom nav
  Settings --> Vault: secrets tab
```

Shared components live under
`nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/`.

- **`DeviceProtectionGate`**
  - **When shown:** Device-key unlock selected while keyring is locked
  - **Purpose:** Enroll a new key or unlock with its stored method.
    See [device setup](vault-session-and-lock.md).
- **`LoginGate`**
  - **When shown:** Vault locked
  - **Purpose:** Get started chooser, unlock local cache, recover a keyring from a sync provider, enrollment
- **`SecretVault`**
  - **When shown:** Authenticated
  - **Purpose:** Primary app — secrets CRUD
- **`AuthStorage`**
  - **When shown:** Keyring → Sync
  - **Purpose:** Manage the keyring's mounts and their per-vault replication
- **Header** **Lock vault**
  - **When shown:** Authenticated
  - **Purpose:** `VaultState.lockVault()` — clear session

### Lock

See [vault-session-and-lock.md](vault-session-and-lock.md). **Lock** is **not**
“delete vault” — it clears the WASM typed session database, the in-memory device
keyring, and sensitive Svelte state. The normal vault login gate remains
visible; choosing device keys starts passkey authorization directly. Passkey
recovery and failed or cancelled attempts use the device-protection gate.

**Test ids:** `header-lock-vault-btn`, `login-create-device-vault-btn`,
`login-connect-storage-btn`, `unlock-vault-btn`, `add-provider-btn`,
`remove-provider-{id}`.

### Login gate (current)

- **No**
  - **Primary UI:** **Get started** — create local vault (device keys), or recover or join a keyring from a sync provider ([recover a keyring from a sync provider](keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider))
- **Yes**
  - **Primary UI:** Unlock with device keys

Legacy login wizard docs (connection × authorization accordion) are superseded
by the unified login gate; see git history before Phase 8 if needed.

---

## 4. VaultState integration

`VaultState` discovers local vaults on `init()` without unsealing the device
keyring. Only after device-key authorization puts the keyring in WASM memory
does it load providers, apply `activeProvider` credentials to `storageMode` /
`githubPat`, and call `ensureProviderSaved()` after successful
connect/enroll/join.

WASM receives one typed `StorageConnection` per call for the active connect
path. Rust produces it from the provider row or draft, and the web layer passes
it through unchanged; only the local connection, `{ mode: "local" }`, is built
in TypeScript. Provider persistence and shaping live in `nook-wasm`/`nook-core`;
the web layer maps snapshots onto `VaultState` via
`manager.load_auth_providers_snapshot()` /
`manager.save_auth_providers_snapshot()` (wrapped by `auth/providers.ts`).

An S3 connection carries the validated `S3Connection`. Its secret access key is
the only secret field, and preparing S3 storage makes no network call.

---

## 5. Sync replication (status)

[Event-log sync](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md)
is the live provider path. The UI uses the local `vault:{store_id}` projection
cache. After a local save, `runFanOutSyncAfterLocalSave` publishes to the
extension and flushes eligible outboxes without refreshing the roster.

- **Multiple sync providers per vault**
  - **Status:** Done — fan-out after local save
- **Single `store_id` across replicas**
  - **Status:** Enforced — `StoreIdMismatch` in `sync/vault_sync.rs`
- **Event-log causal sync**
  - **Status:** Done — [vault-event-log.md](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md)
- **Multi-vault on one browser profile**
  - **Status:** Partial — e2e coverage in `nook-web-app/e2e/multi-vault.spec.ts`; full picker UX still evolving ([vault-session-and-lock.md](vault-session-and-lock.md) §3)

**Do not confuse:** adding a sync provider mounts it on the keyring, so it
replicates every vault that keyring owns. Opening a vault of another keyring
still requires selecting that keyring.

Whole-blob reconciliation and scalar `vault_version` comparison are
historical context in [unified-vault.md](unified-vault.md), not the primary
provider sync path.

### Pulls and roster refresh

The browser starts with the interval Rust supplies, normally 60
seconds. A successful scheduled check can double the delay when every
mount reports no changes, the session and mounts still match and no
join is pending. With the default setting, successive idle checks wait
60, 120 and then 240 seconds. The delay stops growing at four times the
base interval. A change, failed scheduled check or resume returns to
the base interval.

#### Browser wake signals

- **Resume.** Focus, visibility and online events request a pull.
  Hidden tabs suspend automatic checks. Offline tabs pause batches
  that include a cloud provider, even if the batch also contains a
  local folder. A visible tab can still check a local folder alone.
- **Another tab.** After a successful local write fan-out with at least
  one available outbox, the same active session and schedule can send
  `changed` on the same-origin `BroadcastChannel` named
  `nook-vault-sync:${storeId}`. The message carries no event or credential.
  Receiving it resets the delay and requests a check. Pulls do not
  rebroadcast.
- **Coalescing.** The first signal starts a 200 ms timer. Further
  signals share it. If sync stays busy, the wake retries after 500 ms,
  then 1 second, then 2 seconds. A scheduled check that can run cancels
  a pending wake. Stopping sync cancels the timers, closes the channel
  and removes the listeners.

These signals request a fresh check under the current session. They
cannot authorize a sync. Browsers without `BroadcastChannel` still poll.
Remote providers do not send push notifications to this browser. A
change on another device can wait for the next poll or resume.

#### Checking each mount

Authenticated all-provider pulls, including **Sync all**, background
pulls and `runFanOutSyncToProviders`, check each mount separately.
A successful event-log or local-folder pull supplies join requests only
for the same mount, vault and session in this round.
One final roster refresh checks outstanding mounts for remote joins,
projects the local roster and syncs the keyring control log. Standalone
provider and roster requests still run independently.

S3 uses [publisher manifests](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#s3-publisher-manifests)
for vault and keyring discovery. Only an extra browser wake can defer a
confirmed vault pull and its remote join read when the publisher listing
is unchanged. The vault must be unlocked, the mount and credentials must
match and its outbox must be empty. Deferral leaves sync status and
pending invalidations untouched. Keyring sync, other mounts, scheduled
pulls and manual sync still run.

---

## 6. Security notes

- Provider credentials (GitHub PAT, OAuth access tokens, S3 secret
  access key) are **sealed with the device's hybrid age key** (in Rust/WASM)
  before hitting IndexedDB. They are never stored as plaintext. A raw
  `nook_auth` dump exposes age-armored ciphertext, not tokens.
- [Native discovery checkpoints](../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md#resuming-native-cloud-discovery)
  protect provider cursors separately in `nook_db.provider_receipts`.
  Restoring one still requires a fresh authenticated provider request.
- A passkey PRF result derives the local app key or its AES-GCM wrapping
  key. Never persist PRF output or derived keys in plaintext.
- This protects passive copies of both IndexedDB databases. Code already executing
  in the page after authorization can use the in-memory keyring. Code before
  authorization can request a user-verifying passkey ceremony. Passkey protection
  is therefore not a substitute for XSS prevention.
- GitHub PAT in IndexedDB is **storage convenience**, not vault encryption.
  Compromise exposes GitHub repo access, not plaintext vault secrets. Vault
  secrets remain independently encrypted in the vault file.
- An S3 secret access key is storage convenience in the same way. Compromise
  exposes the bucket access that key's policy grants, not plaintext vault
  secrets.
- Reusing the existing local device key means no extra key material and no new
  key-management surface. That key already gates current vault-key envelopes.
- The local device key and encrypted vault blob remain in a separate IDB database
  (`nook_db`). Provider rows live in `nook_auth`. E2E tests clear both on reset.

## 7. OAuth origins and PR previews

Browser OAuth providers are origin-bound.

- **Google Drive origins:** Nook uses Google Keyring Services in the browser.
  Configure the current Google web client for:
  - `https://localhost:5173`
  - `https://localhost:5175`
  - `http://localhost:5173`
  - `https://simple.nokey.sh`
  - `https://simple.meta-secret.io`
  - `https://sentinel.nokey.sh`
  - `https://simple.dev.nokey.sh`
  - `https://sentinel.dev.nokey.sh`
- **CloudKit origins:** Register these groups for the CloudKit JS token:
  - the two interactive localhost origins;
  - the two production vault origins, plus the Simple alias
    `https://simple.meta-secret.io`; and
  - the two stable development vault origins.
  - Treat `https://nokey.sh` and `https://dev.nokey.sh` as public product sites,
    not vault or provider-callback origins.
- **Simple alias origin:** The browser providers accept the exact origin
  `https://simple.meta-secret.io`. Register it in the Google OAuth client's
  Authorized JavaScript origins and the CloudKit API token's allowed origins
  before users rely on Google Drive or iCloud there. The alias is served as soon
  as it is attached. It is a separate browser origin from
  `https://simple.nokey.sh`, so the browser provider treats it as its own app.
- **Local development:** Register `https://localhost:5173` and the
  multi-worktree fallback `https://localhost:5175` explicitly in both provider
  consoles.
  - `task web:dev` creates a trusted local certificate through the repository's
    pinned `mkcert` Docker image.
  - It stores the certificate under `~/.nook/https/` so every worktree reuses the
    same CA.
  - Loopback HTTP remains an internal Playwright transport, not the
    provider-enabled manual development environment.
- **Branding and public pages:** Use `https://nokey.sh/` as the Google/Auth
  Platform public app home page.
  - The root path is the crawlable product and branding page.
  - Vault applications live at `https://simple.nokey.sh` (also served at
    `https://simple.meta-secret.io`) and `https://sentinel.nokey.sh`.
  - Do not user-agent fork the root path for Googlebot. A bot-only version is
    cloaking-prone and makes OAuth review differ from real user behavior.
  - Keep `/about.html` as a compatibility alias whose canonical URL is the root
    page. Do not list it separately in the sitemap.
  - Use static `https://nokey.sh/privacy.html` and
    `https://nokey.sh/terms.html` legal documents so GitHub Pages can serve them
    without the SPA router.
  - Let `robots.txt` allow public root/legal pages and assets while disallowing
    private utility routes.
  - Both vault applications emit `robots.txt` with `Disallow: /`.
- **PR preview deployment:** Deploy both:
  - an internal unified harness; and
  - isolated Cloudflare Pages aliases such as `pr-191.nokey-sh.pages.dev`,
    `pr-191.nokey-simple.pages.dev`, and `pr-191.nokey-sentinel.pages.dev`.
  - Treat the browser origin as the exact scheme, host, and port tuple.
  - Google Authorized JavaScript origins cannot contain paths, queries,
    fragments, or wildcards.
  - One exact PR origin may be added manually for a one-off test.
  - The pattern cannot be represented as
    `https://pr-*.nokey-simple.pages.dev`; origin sprawl is not a durable
    preview strategy.
  - CloudKit API tokens have the same practical constraint when allowed origins
    are restricted to exact domains.
- **Current fallback:**
  [`auth/oauth-origin.ts`](../../../../nook-web/nook-web-shared/src/vault-app/lib/auth/oauth-origin.ts)
  detects both the internal harness and isolated Nook PR aliases.
  - It disables Google Drive and iCloud sign-in with a clear message.
  - Reviewers may still test local, local-folder, and GitHub providers on PR
    previews.
  - Test Google Drive browser OAuth on `https://simple.nokey.sh`,
    `https://simple.meta-secret.io`, `https://sentinel.nokey.sh`, the matching
    `*.dev.nokey.sh` vault origin, or local development.
  - Per-PR aliases intentionally never receive provider credentials.
- **CSP:** Vault CSP (`security-headers.ts` to Cloudflare `_headers`) must keep:
  - `https://accounts.google.com/gsi/client` in `script-src`;
  - `https://cdn.apple-cloudkit.com` in `script-src`; and
  - GIS `frame-src` / `https://accounts.google.com/gsi/` allowances.
  - A CSP that allows only `'self'` scripts fails before any OAuth client-ID or
    origin check. Treat **Failed to load Google Keyring Services** or CloudKit
    JS as an app-header bug, not a provider-console misconfiguration.
  - `connect-src 'self' https:` already admits HTTPS S3 endpoints. Do not widen
    it for S3. A loopback HTTP endpoint is a development and e2e transport,
    as the [S3 endpoint rule](#s3-compatible-storage) describes.
- **CloudKit diagnostics:** A `421` response from `/public/users/caller` usually
  means CloudKit issued the unauthenticated web-auth challenge.
  - It does not by itself prove the API token or origin is wrong.
  - The failure signal is whether the real Apple-controlled sign-in click
    produces a `ckWebAuthToken` through the in-memory token store,
    an Apple message or an existing provider cookie.
  - Keep the Nook sign-in handoff in memory and clear it on teardown.
    Do not scan `sessionStorage` for tokens. Only Rust-sealed credentials
    may persist in Nook.
    Dropping a JavaScript reference cannot guarantee memory erasure.
  - Nook logs the native click path, control shape, sanitized redirect metadata,
    and token-storage presence under `icloud-oauth`.
  - Debug from those entries before rewriting the provider flow.

When reproducing production auth from the shell, include the browser origin:

```sh
curl -H 'Origin: https://simple.nokey.sh' \
  'https://api.apple-cloudkit.com/database/1/iCloud.metasecret.project.com/production/public/users/current?ckAPIToken=...'
```

- **Shell reproduction result:**
  - Without `Origin`, Apple may report `AUTHENTICATION_FAILED` even when the
    token is valid for the registered web origin.
  - With the registered origin, an unauthenticated production request should
    return `AUTHENTICATION_REQUIRED` plus a `redirectURL`.
  - If CloudKit JS wraps that challenge as `UNKNOWN_ERROR` after the real Apple
    click, fall back to the Web Services challenge.
  - Open the returned Apple sign-in URL and listen for the `ckWebAuthToken`
    postMessage.
- **Brave popup behavior:** Brave can open CloudKit JS's Apple window and the
  direct fallback window at the same time.
  - A second `window.open` is often blocked and surfaces as immediate **iCloud
    sign-in failed** while the first Apple window remains open.
  - After a native CloudKit button click, wait for the token or postMessage from
    that existing window. Do not open another popup.
  - Use Brave's direct Web Services challenge as the primary path only for
    programmatic clicks that have not already opened Apple's window.

Alternative provider-preview options:

- **Stable preview origin**
  - **Summary:** Serve previews from one registered origin such as `https://nook-1n8.pages.dev/pr-191/` or `https://preview.nokey.sh/pr-191/` via Worker/path routing.
  - **Trade-off:** Best reviewer UX; requires Cloudflare routing/base-path work and careful static asset paths.
- **Preview OAuth client**
  - **Summary:** Create a separate Google OAuth client for a small set of fixed staging origins.
  - **Trade-off:** Good for staging; still does not solve per-PR subdomains.
- **Backend/redirect broker**
  - **Summary:** Move to an authorization-code flow with PKCE and a fixed redirect/broker origin.
  - **Trade-off:** More secure and flexible, but adds server or Worker state and a larger auth surface.
- **Manual one-off origin**
  - **Summary:** Add the exact PR origin in Google Cloud Console for a specific review.
  - **Trade-off:** Useful for urgent manual testing; not automatable or scalable as the normal PR flow.
