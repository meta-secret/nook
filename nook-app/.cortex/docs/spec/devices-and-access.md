# Devices & access

## Product statement

- **Surface:** The identities hub and the identity **Keys** page are Nook's
  identity-management surface (see
  [unified-workspace.md](unified-workspace.md)). The former Devices & access
  page lives on as Keys at `/identity/keys`.
  - Keys is available before a vault exists, while every vault is locked, and
    while a vault is open.
- **Identity:** An identity is a logical account.
  - It connects protected Nook apps to vault access.
  - App keys implement that relationship internally.
  - It owns per-vault DEKs.
- **Scope:** Explain identity, protection methods, apps, and the vaults that
  identity can open.
  - Do not present this as a universal passkey manager.
- **User abstraction:** Show passkeys and any existing PIN protection.
  - Present each protected installation as an **App** beneath that method.
  - Never present an app key as a peer user-managed key.
  - Keep the public app ID inside an explicit advanced disclosure.
- **Passkey recognition:** Make each passkey recognizable without opening
  diagnostic detail.
  - Lead with its user-defined Nook name or an explicit unnamed state.
  - Show its safe credential fingerprint.
  - Show the user-provided provider label when one exists.
  - Otherwise show a keeper recognized from typed authenticator evidence.
  - Show when Nook first recorded it and when Nook last used it.
  - Use explicit unknown or legacy states when evidence is unavailable.
- **Browser extension:** Treat it as another app installation.
  - The website and the extension are separate apps, each with its own app
    key and passkey. The website only ever uses its own app key.
  - Extension setup enrolls its internal app key into a selected identity.
  - Each further identity it joins gets its own app key, as on the web app;
    see the extension's
    [identity membership](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md#identity-membership).

See
[identity-vault-architecture.md](../../../nook-platform/.cortex/docs/architecture/identity-vault-architecture.md).

## Identity and access model

1. A person owns or joins zero or more identities.
2. An identity contains passkey records and app public keys.
   Creating a vault requires an identity with at least one key.
3. Require a WebAuthn PRF passkey whenever an app key (`app_id`) needs
   new protection. This applies to setup, changes, joining, recovery
   rewrapping, import and restore on the web and in the extension.
   If PRF is unavailable, stop and explain the requirement. A PIN may
   unlock or recover an existing PIN-protected key. Never offer PIN setup.
   The app public key is a member of the identity.
4. The identity generates each vault DEK and wraps it to current app public
   keys.
   A vault cannot hold a DEK by itself.
5. Adding or removing an app key is an identity control log event.
   A one-time invite code carries every owned vault's DEK under its
   passphrase; the new app key signs itself in and wraps them to itself.
   No member approves the join.
   The joined app key then self-enrolls into each Simple vault log.
6. A keyring recovery passphrase is the only passphrase backup. It is a
   member of the identity on no device, whose keys are sealed under four or
   five generated words. It holds every Simple vault's DEK and can add one new
   app key on the device it is typed on. It never counts as a device, and
   removing it rotates every Simple vault before its next write. Vaults have
   no passphrases of their own.
7. Sync providers are replication transports mounted on the identity.
   They never grant identity membership or vault decryption by themselves.
   A Google Drive or iCloud mount records only its shared target: the
   account's Nook root folder or CloudKit share. The provider's sharing
   state lists the accounts authorized to reach it.
8. Passwords and other secret items are vault content, not identity state.

## Evidence and provenance

Stored access facts remain typed by provenance:

- **verified by Nook** — cryptographic app-key unlock or vault open succeeded;
- **reported by browser** — WebAuthn attachment, transports, backup flags,
  AAGUID, or ceremony metadata;
- **named by the user** — the passkey name shown in its inventory row;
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
  person's identity or where a synced passkey resides. The founder may
  no longer be a member.
- **Vault registration.** Show who registered each vault when the signer
  matches exactly one active app. A registration identifies who added the
  vault to this keyring. The original creator may be different.
- **Missing evidence.** Keep unrecorded details unknown. Never substitute
  the site or device reading the backup.

The [provider listing](../../../nook-platform/.cortex/docs/architecture/auth-providers.md#what-the-provider-already-holds)
defines what the picker can disclose before and after a passkey check.

## Persistence boundary

- **Local identity keyring:** Use `local_identity_keyring_v1`.
  - Bind each local identity ID to one independently generated app ID.
  - Store the wrapped app key or deterministic passkey metadata and an
    app-key-sealed event-signing seed.
  - Commit the new keyring entry and identity-directory entry in one IndexedDB
    transaction.
  - Select a new identity only after both records are durable.
  - Reject entries without a sealed signing seed. Never write a plaintext
    private key, signing seed or vault key to IndexedDB.
  - Require the unlocked app's protected signer before activating a
    session, including one opened from a vault listing. Cache only the
    signing public key. Reopen the sealed signer for each signature.
    If protection disappears or membership no longer matches, clear
    the cached public key and stop.
  - Store descriptive dashboard data in a separately versioned access profile.
  - Key each access profile by its local app ID.
  - Missing descriptive data must not prevent app-key unlock.
  - Key identity-sealed sync-provider snapshots by local app ID. There is no
    singleton provider record.
  - When an identity is retired, delete only its app-scoped snapshot.
  - An unlocked manager may write live provider grants only when its in-memory
    app ID matches the grant. Otherwise use the grant's explicit app scope.
  - Extension event import must resolve the protected local key by the grant's
    explicit app ID. It must not substitute the persisted directory selection.
  - Bind the grant's protected local identity selection before importing event
    bytes or provider state. If activation is blocked, abort without either
    mutation.
  - When an extension grant targets another local app ID, select its owning
    protected identity and lock the prior live session before reporting import
    success. The next extension unlock must target the imported grant.
  - Clear decrypted provider grants and provider drafts from web memory
    immediately after an Add identity protection action persists and adopts
    another local app key.
  - Preserve local vault discovery while clearing identity-scoped provider
    secrets, so a cancelled identity unlock cannot hide the local unlock path.
  - Do not auto-open a known vault while **Devices & access** owns an identity
    transition. Re-enter the catalog-driven local unlock path only after the
    user leaves the dashboard.
- **Legacy signer cleanup**
  - Released V1 keyring entries already contain a sealed seed. Authenticate
    the exact protected record, open that seed with the app key and check
    the member's signing public key. Missing protection requires explicit
    authenticated recovery. Never adopt a standalone `signing_seed`,
    even if its public key matches.
  - During unlock or protected keyring publication, remove a plaintext
    duplicate only after verifying the same signer in the protected entry.
    Leave unrelated or malformed rows untouched. Only an explicit full
    installation erase may discard unrelated identities' data.
- **Local identity directory:** Use `identity_directory_v1`.
  - Represent selection as explicit `Empty` or `Selected(identity_id)`.
  - Apply updates in one IndexedDB read-write transaction.
  - Normalize legacy identities connected by a shared app key before enforcing
    unique ownership.
  - Prefer the selected identity as survivor unless a pending genesis marker
    durably references another identity in the connected group.
  - Retain every member and vault grant during the merge.
  - Repeat that marker-aware normalization inside every directory write
    transaction, so a pre-upgrade tab cannot race the initial migration.
  - Do not decode a pending marker for a valid directory without duplicate
    ownership.
  - Persist both encryption and event-signing public keys for members.
  - Treat missing signing keys from older records as unavailable, not inferred.
  - Require a verified signing key for every member in new Simple-vault genesis.
  - Require every stored event's computed ID to match its index and row key.
  - Check the envelope structure of declared protected fields before
    storing signed events. This check cannot sanitize arbitrary extra
    metadata or prove the intended recipient. Opening the envelope
    authenticates its encrypted contents.
  - Validate the event index before writing a new event row.
  - Attach an arriving vault grant to the identity that already owns the
    authorized app key instead of synthesizing duplicate identity ownership.
    Vaults arrive only with their identity, as
    [recover a keyring from a sync provider](../../../nook-platform/.cortex/docs/architecture/identity-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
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
  - Reject event rows absent from the index so a pre-upgrade split write cannot
    hide newer authorization evidence.
  - Reconcile legacy-vault DEKs only from active signed approvals after
    revocation replay.
- **Singleton migration:** On first read, move `identity_record_v1` into the
  directory.
  - Delete the legacy key only after the new directory is durable.
  - Do not support downgrade to a pre-directory build after migration.
  - Treat the local directory as a cache of the replicated identity control
    log. Identity sync applies its members and DEK envelopes locally.
- **Dashboard persistence:** Store non-secret metadata only.
  - Never persist private app keys, PRF output, PIN/passphrases, vault DEKs,
    recovery passphrase words, or plaintext vault contents.
  - Scope passkey metadata by app ID.
  - Delete a competing legacy access profile only when it matches the
    identity-scoped profile.
  - Preserve both access profiles and fail closed when their values differ.
  - Validate each passkey metadata write against the wrapped credential owned
    by that app ID, not the directory selection shared by other tabs.
- **Destructive local recovery:** Quiesce serialized storage work in every tab
  before deleting the inaccessible wrapped app identity.
  - Bind scoped recovery to the initiating tab's app ID instead of the shared
    directory selection.
  - Carry that explicit app ID from the rendered protected-identity snapshot so
    recovery remains targeted after reload and across cleanup retries.
  - Fail closed when that app ID no longer matches a readable directory and
    keyring.
  - When the directory is unreadable but the versioned keyring is valid, use a
    full local-identity reset because identity-to-key ownership cannot be
    established safely.
  - Abort before any write when the versioned keyring cannot be decoded or
    validated.
  - Remove only the explicitly targeted identity's keyring entry.
  - Preserve unrelated local identities and their wrapped app keys.
  - Preserve the selected surviving local identity. Choose another survivor
    only when recovery retired the prior selection.
  - Preserve a Simple genesis marker owned by a remaining local identity.
  - Reject scoped recovery when a pending Sentinel finalization marker cannot
    be attributed safely.
  - Remove only the retired app key's provider snapshot when another local
    identity remains.
  - If cleanup fails after the identity transaction commits, resume the cleanup
    target recorded by the durable marker even when another identity is now
    selected.
  - While that durable cleanup marker remains, block local identity creation and
    activation so a stale cleanup cannot erase replacement credentials.
  - Locked recovery uses the initiating manager's retained app ID before it
    consults persisted selection. A new manager without a retained app ID may
    resolve the persisted selected app ID.
  - Keep the local vault registry so recovery does not erase discoverable vault
    locations.
  - Keep destructive recovery visible when identity-directory metadata is
    corrupt or future-incompatible. An unreadable directory must not trap the
    browser in an error state with no recovery action.
  - When recovery leaves only peer-owned identity members and no local keyring
    entry, allow the ordinary protection flow to create a new independent local
    identity after recovery cleanup completes.
  - Never let a racing peer write restore the retired identity after cleanup.
  - After scoped recovery quiesces peer tabs, reload those tabs on both success
    and failure so none remain permanently suspended from storage work.
  - Wait for every open peer tab before deleting, not only those that answer
    at once: each tab holds a presence Web Lock while it listens, and a tab
    too busy to answer quickly is still waited for until the deadline.
    Reloading a tab before it cleaned up keeps its session data.
  - If recovery preserves another local identity, direct the user to unlock a
    remaining identity. Ask for a new passkey only when no local identity
    survives.

## Interaction requirements

The Access canvas is identity-centric:

- center: the selected **Identity** hub;
- left: passkeys or PINs with their subordinate Nook apps;
- right: vaults whose DEKs the identity holds;
- edges: protection method → app → identity → vaults.

Current dashboard requirements:

- The locked identities hub and the authenticated workspace share the same
  Keys dashboard.
- Keys opens at `/identity/keys`; `/devices-access` remains an alias.
- Browser Back and Forward must update the locked dashboard from the current
  workspace route.
- `/vault` remains the secrets workspace only.
- Create-vault flows require identity creation first when no identity exists.
- The Keys page leads with an identity chip row.
  - Every local identity remains visible while one identity is selected.
  - Each identity chip shows its app count and vault count.
  - The selected identity's detail follows below the chips on every width.
- The identities hub shows one keyring at a time. **Switch keyring**
  starts a local switch or previews another installation. **Create
  keyring** and **Join keyring** provide separate ways to add a keyring.
- Selecting a chip on the Keys page changes the local browse context
  without changing the persisted authorization selection.
- The directory and access evidence derive current-installation ownership from
  the same live Rust session app key.
  - Rust returns the directory, current-browser ownership, and access evidence
    in one identity-bound snapshot. Presentation code must not resolve them as
    independent requests.
  - A locked browser may fall back to its persisted protected app ID.
  - A locked tab that retains an app ID must resolve that exact local keyring
    entry even when another tab changes the shared directory selection.
  - An unlocked tab must resolve vault creation and other identity-owned
    mutations from its live app key. Another tab's persisted selection cannot
    redirect or block those operations.
  - Rust/WASM projects each identity's locally known vault-access rows together
    with the identity directory. Presentation code must not infer grants by
    intersecting identity and vault snapshots.
  - A combined snapshot carries the manager's real unlock state. Retaining a
    public app ID after lock must not present the identity as unlocked.
  - Each local identity's vault rows use only access profiles belonging to that
    identity's local app keys.
- **Add identity** is the primary chip-row action.
  - It reveals the existing browser-protection widget in the detail column.
  - Opening or cancelling the widget is non-persistent and must not advance the
    cross-tab storage generation.
  - The widget creates a distinct passkey-protected app key.
  - When a pending join reserves a PIN-protected app key, keep that key
    for the request and register a separate passkey for the new identity.
  - Pending Simple or Sentinel vault creation, or unfinished recovery cleanup,
    blocks identity creation and activation until that transition finishes.
  - Cancelling or failing protection leaves the prior unlocked web and Rust
    session, directory, and keyring unchanged.
  - Leaving setup restores the selected identity's persisted protection state.
  - If navigation closes the dashboard while a browser protection ceremony is
    running, defer cancellation of the immutable creation intent until that
    Rust/WASM action settles. Do not access the manager concurrently.
  - Clear the prior vault UI session only after new protection commits and Rust
    adopts the new app key.
  - Successful protection adds and selects the identity atomically.
- The browser-protection widget does not appear at the bottom of the default
  dashboard.
- Selecting an identity protected on this browser offers **Use identity**.
  - Activation changes the persisted selection.
  - Activation uses ordinary serialized storage and does not advance the
    destructive-recovery storage generation.
  - Other tabs retain their live app-key sessions after activation.
  - The prior in-memory app key, vault session, and decrypted provider state
    are cleared.
  - The selected identity must authenticate before opening vaults.
- The selected identity defaults to a protection and app inventory.
  - The current protector appears as the managed row.
  - Apps connected to the identity appear beneath that row.
  - Apps with no locally known protector appear in an app group.
  - Another installation is described as linked to the identity.
  - The UI must not claim that the current passkey unlocks that installation.
  - The passkey row owns its rename action.
  - App names from another installation are read-only.
  - The public app ID appears only after opening **Advanced**.
  - Internal app-key terminology does not appear in the primary inventory.
- A List/Graph control switches between the flat key inventory and relationship
  graph for the same selected identity.
  - The representations are mutually exclusive and never appear one after the
    other in the same content area.
  - The graph is supporting access detail rather than the primary identity
    selector.
  - Vault browsing remains available inside that relationship detail.
  - It renders only when the browsed identity owns the current browser app key.
  - Another installation receives an explicit local-key-unavailable state.
- The relationship graph labels the internal app-key node as **App**.
  - It reads as protection method → app → identity → vault.
  - Raw app-key identifiers and cryptographic terminology remain internal.
- App enrollment begins from **Identity → Devices**.
  - A member issues a one-time identity invite code there.
  - For a Google Drive or iCloud mount, the member picks one authorized
    account with write access. The code names that account and the shared
    target, never a provider credential. Issuing it grants no provider access.
  - The joining installation connects the code's mount and joins at once.
    For Google Drive it signs in with the named account; for iCloud it accepts
    the share.
  - An invite uses the app key this browser protects. A fresh local
    identity can adopt the invited identity’s ID. It must have one
    member, no vault keys and an empty local identity log.
  - If the directory refuses to bind that key because another identity
    owns it, the join stops. The existing keyring stays intact.
    `InviteRefusal::KeyInUse` selects `errors.identity_join.passkey_in_use`.
    The message explains that the browser’s passkey already holds a
    keyring and suggests another browser profile.
  - This refusal leaves the invite usable until it expires or someone
    redeems it. A separate [join request](../../../nook-platform/.cortex/docs/architecture/provider-identity-decisions.md#ask-to-join)
    stages a fresh key for approval.
  - A member renames or revokes apps there. An invite requires no
    separate approval.
- Recovery passphrases are keys on the ring in **Keys management**.
  - Adding one takes a label and a Standard or High choice, then shows the
    generated words once and asks for them to be typed back.
  - Each row shows its label and level and removes it.
  - A device a passphrase approved shows which passphrase approved it.
  - Login offers **Recover with passphrase** beside joining with an invite.
  - The selected-identity inventory lists connected apps; it does not create
    a local app key itself.
- The primary surface omits access-evidence inspection and browser-reported
  ceremony fields.
- Raw passkey credential bytes never appear.
- The Access frame uses a wider measure than the secrets workspace so Graph
  and the key inventory can occupy the content column.

## Related records

- [identity-vault-architecture.md](../../../nook-platform/.cortex/docs/architecture/identity-vault-architecture.md)
- [vault-event-log.md](../../../nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md)
- [browser-extension.md](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md)
