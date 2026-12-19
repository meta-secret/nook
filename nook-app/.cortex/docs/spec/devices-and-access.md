# Devices & access

## Product statement

- **Surface:** The keyrings hub and the keyring **Keys** page are Nook's
  keyring-management surface (see
  [unified-workspace.md](unified-workspace.md)). The former Devices & access
  page lives on as Keys at `/identity/keys`.
  - Keys is available before a vault exists, while every vault is locked, and
    while a vault is open.
- **Keyring:** A keyring is a logical account.
  - It connects protected Nook apps to vault access.
  - App keys implement that relationship internally.
  - It owns per-vault DEKs.
- **Scope:** Explain keyring, protection methods, apps, and the vaults that
  keyring can open.
  - Do not present this as a universal passkey manager.
- **User abstraction:** Show passkeys as the protection method.
  - Present each protected installation as an **App** beneath that method.
  - Never present an app key as a peer user-managed key.
  - Keep the public app ID inside an explicit advanced disclosure.
- **Passkey recognition:** Make each passkey recognizable without opening
  diagnostic detail.
  - Lead with its Nook label or an explicit unnamed state.
  - Show its safe credential fingerprint.
  - Show the user-provided provider label when one exists.
  - Otherwise show a keeper recognized from typed authenticator evidence.
  - Show when Nook first recorded it and when Nook last used it.
  - Use explicit unknown states when evidence is unavailable.
- **Browser extension:** Treat it as another app installation.
  - The website and the extension are separate apps, each with its own app
    key and local protection. The website only ever uses its own app key.
  - Extension setup enrolls its internal app key into a selected keyring.
  - Each further keyring it joins gets its own app key, as on the web app;
    see the extension's
    [keyring membership](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md#keyring-membership).

See
[keyring-vault-architecture.md](../../../nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md).

## Device passkey enrollment

Every new Nook device passkey uses High security in the web app and browser
extension. Rust enforces `AntiHacker` even when an older caller requests
Standard. The passkey protects a fresh installation key wrapped in local
storage. This rule applies to device protection only. Website passkeys
stored as vault items keep their own registration flow.

- Assign the localized default label “Nook device” automatically. Omit the
  name field and mode picker. Users can still rename a passkey in **Keys**.
- Start registration only on explicit user action. The welcome screen omits
  the storage loss warning from both visible text and accessible descriptions.
  A synced passkey alone cannot recreate a lost High security key. Keep the
  [post-creation guidance](unified-workspace.md#first-run) on protecting access.
- On a fresh installation, **Use existing passkey** protects a new local
  key with High security. Explicit recovery of an existing Standard device
  can still derive its original key. Preserve Standard unlock and recovery
  without migrating stored records. Keep explicit device passphrase setup available
  where supported.

## Keyring and access model

1. A person owns or joins zero or more keyrings.
2. A keyring contains passkey records and app public keys.
   Creating a vault requires a keyring with at least one key.
3. Default to WebAuthn PRF for the local app key (`app_id`). Apply the
   [device passphrase exception](../../../../.cortex/teams/security/architecture/security-architecture.md#locked-and-unlocked-boundary)
   only to explicit enrollment and unlock of a local wrapped key.
   The app public key is a member of the keyring.
4. The keyring generates each vault DEK and wraps it to current app public
   keys.
   A vault cannot hold a DEK by itself.
5. Adding or removing an app key is a keyring control log event.
   A one-time invite code carries every owned vault's DEK under its
   passphrase; the new app key signs itself in and wraps them to itself.
   No member approves the join.
   The joined app key then self-enrolls into each Simple vault log.
6. A keyring recovery passphrase is the only passphrase backup. It is a
   member of the keyring on no device, whose keys are sealed under four or
   five generated words. It holds every Simple vault's DEK and can add one new
   app key on the device it is typed on. It never counts as a device, and
   removing it rotates every Simple vault before its next write. Vaults have
   no passphrases of their own.
7. Sync providers are replication transports mounted on the keyring.
   They never grant keyring membership or vault decryption by themselves.
   A Google Drive or iCloud mount records only its shared target: the
   account's Nook root folder or CloudKit share. The provider's sharing
   state lists the accounts authorized to reach it.
8. Passwords and other secret items are vault content, not keyring state.

## Evidence and provenance

Stored access facts remain typed by provenance:

- **verified by Nook** — cryptographic app-key unlock or vault open succeeded;
- **reported by browser** — WebAuthn attachment, transports, backup flags,
  AAGUID, or ceremony metadata;
- **named by the user** — a name the person supplied or edited explicitly.
- **last-known** — cached evidence from an earlier session; or
- **unknown** — unavailable, unsupported, or predating collection.

WebAuthn cannot inventory external passkey managers.
The primary card may show a recognized keeper as a storage clue.
It must not claim a physical storage location or enumerate other credentials.
Raw attachment, transport, AAGUID, browser, platform, and backup observations
remain diagnostic details.

Registration evidence may include an authenticator GUID.
Nook maps known GUIDs to a typed keeper name such as Apple Passwords,
Proton Pass, or Google Password Manager.
That name may appear as the passkey's **Stored with** value.
It is a clue about this credential, not an inventory of the keeper.

A synced passkey is shown as provider-available.
It is never shown as stored on one physical laptop.

### Recognizing a keyring in a backup

When several keyrings share a provider, help the user choose a passkey
without starting a WebAuthn request.

- **Site.** Show the browser origin that started the keyring log.
  A vault can have a different registration site. Neither site identifies
  a website saved inside the vault.
- **Passkey domain.** Show the relying party ID from a successful passkey
  operation when recorded. For example, `https://localhost:5173` and
  `https://localhost:5175` are different origins. Both can use the
  relying party ID `localhost`. The hint alone cannot identify a
  credential or prove it opens this keyring.
- **Creator.** Identify the founding installation after proof of membership.
  A reported platform describes that installation. It cannot establish a
  person's keyring or where a synced passkey resides. The founder may
  no longer be a member.
- **Vault registration.** Show who registered each vault when the signer
  matches exactly one active app. A registration identifies who added the
  vault to this keyring. The original creator may be different.
- **Missing evidence.** Keep unrecorded details unknown. Never substitute
  the site or device reading the backup.

The [provider listing](../../../nook-platform/.cortex/docs/architecture/auth-providers.md#what-the-provider-already-holds)
defines what the picker can disclose before and after a passkey check.

## Persistence boundary

- **Local key store:** Use `local_identity_keyring_v1` for `LocalKeyStoreV2`.
  - Bind each local keyring ID to one independently generated app ID.
  - Store the wrapped app key or deterministic passkey metadata and an
    app-key-sealed event-signing seed.
  - Commit the new local key store entry and keyring-directory entry in one IndexedDB
    transaction.
  - Select a new keyring only after both records are durable.
  - Reject entries without a sealed signing seed. Never write a plaintext
    private key, signing seed or vault key to IndexedDB.
  - Require the unlocked app's protected signer before activating a
    session, including one opened from a vault listing. Cache only the
    signing public key. Reopen the sealed signer for each signature.
    If protection disappears or membership no longer matches, clear
    the cached public key and stop.
  - Store descriptive dashboard data in a separately versioned access profile.
  - Key local access profiles by app ID. Verified companion sessions without
    a protected local app key use a separate profile. Require `verifiedVaults`,
    even when empty. A recorded passkey must include typed timestamps
    and browser observations.
  - Initialize a profile only when its row is absent. Reject malformed or
    unsupported rows without overwriting them. Failure to update descriptive
    data must not undo a successful app-key unlock.
  - Scope app-key-sealed sync-provider snapshots by local app ID. There is no
    singleton provider record.
  - When a keyring is retired, delete only its app-scoped snapshot.
  - An unlocked manager may write live provider grants only when its in-memory
    app ID matches the grant. Otherwise use the grant's explicit app scope.
  - Extension event import must resolve the protected local key by the grant's
    explicit app ID. It must not substitute the persisted directory selection.
  - Bind the grant's protected local keyring selection before importing event
    bytes or provider state. If activation is blocked, abort without either
    mutation.
  - When an extension grant targets another local app ID, select its owning
    keyring and lock the prior live session before reporting import
    success. The next extension unlock must target the imported grant.
  - Clear decrypted provider grants and provider drafts from web memory
    immediately after an Add keyring protection action persists and adopts
    another local app key.
  - Preserve local vault discovery while clearing keyring-scoped provider
    secrets, so a cancelled keyring unlock cannot hide the local unlock path.
  - Do not auto-open a known vault while **Devices & access** owns a keyring
    transition. Re-enter the catalog-driven local unlock path only after the
    user leaves the dashboard.
  - Require the selected app's sealed signer. A public key cannot restore
    a missing private key. Reject unsupported local key stores without replacing them.
- **Local keyring directory:** Use `identity_directory_v1`.
  - Represent selection as explicit `Empty` or `Selected(keyring_id)`.
  - Apply updates in one IndexedDB read-write transaction.
  - Reject repeated keyring IDs and app keys assigned to more than one
    keyring. Never merge owners, members or grants during a read.
  - Persist both encryption and event-signing public keys for members.
  - A new local member can have an unavailable signing key until setup
    supplies it. Never infer a signer.
  - Require a verified signing key for every member in new Simple-vault genesis.
  - Require every stored event's computed ID to match its index and row key.
  - Check the envelope structure of declared protected fields before
    storing signed events. This check cannot sanitize arbitrary extra
    metadata or prove the intended recipient. Opening the envelope
    authenticates its encrypted contents.
  - Validate the event index before writing a new event row.
  - Attach an arriving vault grant to the keyring that already owns the
    authorized app key instead of synthesizing duplicate keyring ownership.
    Vaults arrive only with their keyring, as
    [recover a keyring from a sync provider](../../../nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
    states.
- **Simple genesis marker:** Use `pending_simple_genesis_v1`.
  - Store `storeId`, `identityId`, `createdAt`, and `eventState`.
  - Make the marker durable before event creation and resume it after reload.
- **Genesis event state:** Use `awaiting-event` or `event-pinned`.
  - Let the pinned variant own the complete signed `eventYaml` and an
    app-key-sealed `signingSeedEnvelope` before the first event-log write.
  - Retry by opening and reusing that exact pair. After pinning, reload
    the protected signer. Require agreement with the proposed signer,
    the pinned signer and the event actor before saving the event.
- **Strict marker decoding:** Reject a marker that lacks any current field or
  carries an unknown event state; there is no upgrade path for older markers.
- **Failed or imported genesis:**
  - Resume pinned or partially written genesis from the same marker.
  - Clear decrypted UI state and sync before showing the failure.
  - Require every event named by the roster index to exist and have a valid
    event ID; missing or malformed evidence fails authorization closed.
  - Reject duplicate index entries and event rows absent from the index.
  - Import only with a known checkpoint epoch and a verified grant to the
    enrolled app key. Derive active approvals after replaying revocations.
- **Keyring sync** applies members and DEK envelopes from the replicated
  keyring control log to the local directory.
- **Dashboard persistence:** Store non-secret metadata only.
  - Never persist private app keys, PRF output, vault DEKs,
    recovery passphrase words, or plaintext vault contents.
  - Scope passkey metadata by app ID.
  - Scoped recovery removes the retired app's profile and preserves the
    companion profile. A full installation reset clears both.
  - Validate each passkey metadata write against the wrapped credential owned
    by that app ID, not the directory selection shared by other tabs.
- **Destructive local recovery:** Quiesce serialized storage work in every tab
  before deleting the inaccessible wrapped app identity.
  - Bind scoped recovery to the initiating tab's app ID instead of the shared
    directory selection.
  - Carry that explicit app ID from the rendered protected-keyring snapshot so
    recovery remains targeted after reload and across cleanup retries.
  - Fail closed when that app ID no longer matches a readable directory and
    keyring.
  - When the directory is unreadable but the versioned local key store is valid, use a
    full local-keyring reset because keyring-to-key ownership cannot be
    established safely.
  - Abort before any write when the versioned local key store cannot be decoded or
    validated.
  - Remove only the explicitly targeted keyring's local key store entry.
  - Preserve unrelated local keyrings and their wrapped app keys.
  - Preserve the selected surviving local keyring. Choose another survivor
    only when recovery retired the prior selection.
  - Preserve a Simple genesis marker owned by a remaining local keyring.
  - Reject scoped recovery when a pending Sentinel finalization marker cannot
    be attributed safely.
  - Remove only the retired app key's provider snapshot when another local
    keyring remains.
  - If cleanup fails after the keyring transaction commits, resume the cleanup
    target recorded by the durable marker even when another keyring is now
    selected.
  - While that durable cleanup marker remains, block local keyring creation and
    activation so a stale cleanup cannot erase replacement credentials.
  - Locked recovery uses the initiating manager's retained app ID before it
    consults persisted selection. A new manager without a retained app ID may
    resolve the persisted selected app ID.
  - Keep the local vault registry so recovery does not erase discoverable vault
    locations.
  - Keep destructive recovery visible when keyring-directory metadata is
    corrupt or future-incompatible. An unreadable directory must not trap the
    browser in an error state with no recovery action.
  - When recovery leaves only peer-owned keyring members and no local keyring
    entry, allow the ordinary protection flow to create a new independent local
    keyring after recovery cleanup completes.
  - Never let a racing peer write restore the retired keyring after cleanup.
  - After scoped recovery quiesces peer tabs, reload those tabs on both success
    and failure so none remain permanently suspended from storage work.
  - Wait for every open peer tab before deleting, not only those that answer
    at once: each tab holds a presence Web Lock while it listens, and a tab
    too busy to answer quickly is still waited for until the deadline.
    Reloading a tab before it cleaned up keeps its session data.
  - If recovery preserves another local keyring, direct the user to unlock a
    remaining keyring. Ask for a new passkey only when no local keyring
    survives.

## Interaction requirements

The Access canvas is keyring-centric:

- center: the selected **Keyring** hub;
- left: passkeys with their subordinate Nook apps;
- right: vaults whose DEKs the keyring holds;
- edges: protection method → app → keyring → vaults.

Current dashboard requirements:

- The locked keyrings hub and the authenticated workspace share the same
  Keys dashboard.
- Keys opens at `/identity/keys`; `/devices-access` remains an alias.
- Browser Back and Forward must update the locked dashboard from the current
  workspace route.
- `/vault` remains the secrets workspace only.
- Create-vault flows require keyring creation first when no keyring exists.
- The Keys page leads with a keyring chip row.
  - Every local keyring remains visible while one keyring is selected.
  - Each keyring chip shows its app count and vault count.
  - The selected keyring's detail follows below the chips on every width.
- The keyrings hub shows one keyring at a time. **Switch keyring**
  starts a local switch or previews another installation. **Create
  keyring** and **Join keyring** provide separate ways to add a keyring.
- Selecting a chip on the Keys page changes the local browse context
  without changing the persisted authorization selection.
- The directory and access evidence derive current-installation ownership from
  the same live Rust session app key.
  - Rust returns the directory, current-browser ownership, and access evidence
    in one keyring-bound snapshot. Presentation code must not resolve them as
    independent requests.
  - A locked browser may fall back to its persisted protected app ID.
  - A locked tab that retains an app ID must resolve that exact local keyring
    entry even when another tab changes the shared directory selection.
  - An unlocked tab must resolve vault creation and other keyring-owned
    mutations from its live app key. Another tab's persisted selection cannot
    redirect or block those operations.
  - Rust/WASM projects each keyring's locally known vault-access rows together
    with the keyring directory. Presentation code must not infer grants by
    intersecting keyring and vault snapshots.
  - A combined snapshot carries the manager's real unlock state. Retaining a
    public app ID after lock must not present the keyring as unlocked.
  - Each local keyring's vault rows use only access profiles belonging to that
    keyring's local app keys.
- **Add keyring** is the primary chip-row action.
  - It reveals the existing browser-protection widget in the detail column.
  - Opening or cancelling the widget is non-persistent and must not advance the
    cross-tab storage generation.
  - The widget creates a distinct passkey-protected app key.
  - Pending Simple or Sentinel vault creation, or unfinished recovery cleanup,
    blocks keyring creation and activation until that transition finishes.
  - Cancelling or failing protection leaves the prior unlocked web and Rust
    session, directory, and keyring unchanged.
  - Leaving setup restores the selected keyring's persisted protection state.
  - If navigation closes the dashboard while a browser protection ceremony is
    running, defer cancellation of the immutable creation intent until that
    Rust/WASM action settles. Do not access the manager concurrently.
  - Clear the prior vault UI session only after new protection commits and Rust
    adopts the new app key.
  - Successful protection adds and selects the keyring atomically.
- The browser-protection widget does not appear at the bottom of the default
  dashboard.
- Selecting a keyring protected on this browser offers **Use keyring**.
  - Activation changes the persisted selection.
  - Activation uses ordinary serialized storage and does not advance the
    destructive-recovery storage generation.
  - Other tabs retain their live app-key sessions after activation.
  - The prior in-memory app key, vault session, and decrypted provider state
    are cleared.
  - The selected keyring must authenticate before opening vaults.
- The selected keyring defaults to a protection and app inventory.
  - The current protector appears as the managed row.
  - Apps connected to the keyring appear beneath that row.
  - Apps with no locally known protector appear in an app group.
  - Another installation is described as linked to the keyring.
  - The UI must not claim that the current passkey unlocks that installation.
  - The passkey row owns its rename action.
  - App names from another installation are read-only.
  - The public app ID appears only after opening **Advanced**.
  - Internal app-key terminology does not appear in the primary inventory.
- A List/Graph control switches between the flat key inventory and relationship
  graph for the same selected keyring.
  - The representations are mutually exclusive and never appear one after the
    other in the same content area.
  - The graph is supporting access detail rather than the primary keyring
    selector.
  - Vault browsing remains available inside that relationship detail.
  - It renders only when the browsed keyring owns the current browser app key.
  - Another installation receives an explicit local-key-unavailable state.
- The relationship graph labels the internal app-key node as **App**.
  - It reads as protection method → app → keyring → vault.
  - Raw app-key identifiers and cryptographic terminology remain internal.
- App enrollment begins from **Keyring → Devices**.
  - A member issues a one-time keyring invite code there.
  - For Google Drive, default to the signed-in account. Use the
    [sharing flow](../../../nook-platform/.cortex/docs/architecture/auth-providers.md#authorized-accounts)
    only when the member chooses another account.
  - For iCloud, choose a participant with write access.
  - The code names the account and shared target. It contains no
    credentials for either service. The joining device signs in with
    the named Google account or accepts the iCloud share.
  - An invite uses the app key this browser protects. A fresh local
    keyring can adopt the invited keyring’s ID. It must have one
    member, no vault keys and an empty local keyring log.
  - If the directory refuses to bind that key because another keyring
    owns it, the join stops. The existing keyring stays intact.
    `InviteRefusal::KeyInUse` selects `errors.identity_join.passkey_in_use`.
    The message explains that the browser’s passkey already holds a
    keyring and suggests another browser profile.
  - This refusal leaves the invite usable until it expires or someone
    redeems it. A separate [join request](../../../nook-platform/.cortex/docs/architecture/provider-keyring-decisions.md#ask-to-join)
    stages a fresh key for approval.
  - A member renames or revokes apps there. An invite requires no
    separate approval.
- Recovery passphrases are keys on the ring in **Keys management**.
  - Adding one takes a label and a Standard or High choice, then shows the
    generated words once and asks for them to be typed back.
  - Each row shows its label and level and removes it.
  - A device a passphrase approved shows which passphrase approved it.
  - Login offers **Recover with passphrase** beside joining with an invite.
  - The selected-keyring inventory lists connected apps; it does not create
    a local app key itself.
- The primary surface omits access-evidence inspection and browser-reported
  ceremony fields.
- Raw passkey credential bytes never appear.
- The Access frame uses a wider measure than the secrets workspace so Graph
  and the key inventory can occupy the content column.

## Related records

- [keyring-vault-architecture.md](../../../nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md)
- [vault-event-log.md](../../../nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md)
- [browser-extension.md](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md)
