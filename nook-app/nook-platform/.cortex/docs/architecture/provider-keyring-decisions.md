# Keyring Decisions on a Sync Provider

## Overview

A sync provider's Nook folder can hold keyrings other than the one in use.
Passkeys and devices belong to keyrings, not vaults, so everything the user
decides about what a provider holds is decided per keyring. Google Drive
lists linked vaults and devices under their keyring for inspection.

Two screens read the folder. Setup (first run, and adding a sync provider to
the keyring in use) gives each keyring one [setup action](#setup-action)
that runs at once. The recovery screen has no keyring in use. Each
recovery decision button runs its action for one keyring. An S3 location
is read the same way on first run and on the recovery screen, but its
Sync page wizard lists no keyrings.

On the recovery screen:

- Every provider lists the keyrings it holds: Google Drive, GitHub, S3,
  iCloud, and a local folder alike.
  - A keyring is listed whether it owns several vaults, one, or none.
  - No vault opens on its own, not even a location's only one.
- A location that lists no keyring says none was found there. The user can
  pick another provider. An eligible empty Google Drive location also
  offers [Create a keyring](auth-providers.md#create-a-keyring-from-an-empty-drive-listing)
  to enter first-run setup using the current Drive sign-in.
- A keyring recovered or joined there keeps that provider.
  - The provider is saved for it, and its log syncs.
  - The page lands on the keyrings page with that keyring.
  - Its vaults open from its card.

This record owns the rules and the keyring operations behind them. The
[keyring architecture](keyring-vault-architecture.md) owns keyring, app key,
and DEK ownership, and the rule that a provider keeps keyrings, not vaults
([recover a keyring from a sync provider](keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)). The [provider listing](auth-providers.md#what-the-provider-already-holds)
owns what is read from the provider without a key.

## Rules

- **Keyring actions.** Setup and recovery actions target one keyring. The
  linked vault and device rows on a Drive card are read-only.
- **Recovery decisions.** The card offers the actions Rust allows for the
  keyring. Pressing a button runs that action. Other decisions are disabled
  while it runs.
- **Passkey checks.**
  - An explicit passkey check can reveal names in memory. Adding the
    keyring requires a separate action. See
    [the Drive listing](auth-providers.md#what-the-provider-already-holds)
    for its metadata and name sources.
- **Keyring boundaries.** A successful add action gives the keyring its
  own entry in this browser.

**Prohibited:** offer "Import as a separate vault" on one vault row while the
same keyring offers "Ask to join".

**Required:** group the ways in under the keyring. Keep linked details
separate from those actions.

## Decisions by standing

Rust decides each keyring's standing and the decisions it allows.

- **This browser** (its app key is a member of the keyring's log)
  - No decision: the keyring syncs through its mount.
- **Other keyring here** (another keyring on this browser was granted its
  vaults)
  - No decision: its vaults open from that keyring.
- **Opens with a checked passkey** (a checked passkey re-derives a member
  app key)
  - **Add to this browser:** the keyring joins this browser's directory as
    its own keyring, beside the one in use.
- **Not on this browser** (nothing was checked)
  - On the recovery screen, **Open with my passkey** prompts for a passkey
    to add the keyring. **Ask to join** requests membership.
  - With a keyring in use: **Ask to join**.
- **Not opened by the checked passkeys**
  - **Ask to join:** a join request to the keyring's devices.
- **Join requested** (the keyring's log holds this browser's unanswered
  request)
  - No decision: a device of the keyring answers it.
- **Join denied** (a device denied this browser's request)
  - **Ask to join** again.
- **Join approved** (this browser's key is a member; the keyring is not
  added here yet)
  - **Finish joining:** add the keyring to this browser.

Where this browser may ask to join, or waits on a request it asked, and the
keyring's log lists a recovery passphrase, Rust also offers **Recover with
passphrase**, before **Ask to join**.

- Pressing **Recover with passphrase** starts recovery for that keyring.
- This browser's fresh key comes first, as for asking: the device protection
  gate, or a new local keyring's key ceremony.
- The words of one of its passphrases are typed next, in place of the list.
- Once Rust accepts them, the keyring is added here as after an approved
  join, and the page keeps the provider for it, as for any keyring
  recovered there.
- A local folder is a copy of a browser's store, not a connection, so a
  vault the keyring granted opens from its card through the folder's own
  records.
- **Choose another way**, a quiet action beside **Recover**, returns to
  the list and joins nothing.

See [recover a keyring with a recovery passphrase](keyring-vault-architecture.md#recover-a-keyring-with-a-recovery-passphrase).

## Setup action

Setup covers first run and adding Google Drive from the Sync page. Rust
derives the keyring's setup action from its standing (`KeyringSetup`).
Pressing the action runs it at once.
The separate passkey check can reveal names in Drive setup. First-run
discovery labels the existing `finishJoining` decision **Open**. The
action still rechecks membership against the signed log.

- **This browser, first run:** **Open** finishes joining with
  the provider’s log and the member’s grants. The protected staging entry
  becomes the chosen keyring. Saving the connection and syncing leads
  to the invitation step without opening or creating a vault.
- **This browser, keyring in use:** **In use** (no action).
- **Join approved:** **Open** on first run and **Continue** in Sync.
- **Passkey in use:** **Continue** (Add to this browser,
  `addWithPasskeyInUse`). The key is a member, but here it already holds the
  keyring in use, which has its own log or vaults, and one key holds one
  keyring. One tap of the passkey that protects the key in use (no new
  passkey) wraps a new key for the keyring (`PasskeyWrappedLocal`, the same
  PRF input). The key in use then adds that key itself (`member-approved`,
  `same-as` the key in use) at the provider: no other device answers. The
  keyring is added beside the one in use, which stays selected. This
  browser's directory lists the key in use under the keyring it holds
  only; the added keyring's record leaves it out, though its log still lists
  it for the browser that holds the keyring with it. The addition is decided
  locally before the provider sees it, and a key in use that is no member is
  refused before the passkey is asked for.
- **Opens with a checked passkey:** **Continue** (Add to this browser).
- **Join requested:** **Waiting** (Check again).
- **Not on this browser, not opened, or join denied:** **Request to join**.
- **Other keyring here:** no action.

- On first run, **Create new keyring** is a separate choice after the
  list. Only this path asks for a first vault name and creates it on
  confirmation. An empty listing still requires explicit creation.
  With a keyring already in use, connecting it saves that keyring
  on the provider.
- A keyring Continue adds beside the keyring in use (Add to this
  browser, or the passkey in use) ends adding the provider there. The
  sign-in is bound to the account's Nook folder and saved for the added
  keyring, sealed to its key here (`save_added_keyring_providers`), so it
  syncs without another sign-in. Nothing is saved or synced for the keyring
  in use, no Sync page shows in between, and the hub says "{keyring} was
  added to this browser".
- With a keyring in use, **This browser** is that keyring, so Rust
  answers `InUse` and its card has no action. On first run nothing is in
  use yet, so the same standing continues on the keyring. Another action
  re-reads the folder when it finishes.
- The card's tag says what this browser's passkey is to the keyring:
  **In use here** (only with a keyring in use), **Member**, **Not a
  member**, **Join requested**, or **Join request denied**.
- A passkey made for Nook before re-derives the same app key, so a keyring
  it is a member of reads as **Join approved** with no extra tap. That holds
  only while the key's keyring here is still fresh (no log, no vaults, no
  other member). Otherwise it reads as **Passkey in use** and is added under
  a new key the same passkey protects.
- A refusal from Rust reaches the user with its reason after the failed
  action, not as a bare "could not" sentence.
- A new passkey is a member of nothing: every keyring asks to join.
- Setup may instead create a new keyring. `name_fresh_keyring` accepts
  the explicit name while the keyring is still fresh. An unlocked active
  app member can rename an established keyring from its **Overview**.
  Both actions publish a
  [signed name](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#readable-keyring-names-in-the-signed-log)
  for the actor's own keyring through its mounts.

## Operations

### Add to this browser

- Preconditions:
  - A passkey re-derived an app key listed as a member of the keyring's log.
  - The same passkey re-derived the event signer the log lists for that
    member.
- Effect:
  - The directory gains the keyring under its **original** id, adopted from
    the provider's keyring log.
  - The app key is stored under that keyring, protected by the same passkey,
    with the passkey's derived signer.
  - The keyring in use stays selected; the user switches in Keyrings.
    When no keyring is in use, the added one is.
- In place today:
  - `add_keyring_with_passkey` takes the source, the keyring id, and the
    relying party, and asks for one passkey.
  - `PasskeyKeyringAddition` in `nook-core` decides the addition from the
    source's keyring log, without passkey recovery.
  - An active member whose listed signer the passkey derives adds the
    keyring under its original id, with the members the log lists and the
    key's grant for each vault at its current key epoch.
  - The directory can use the verified readable name. A member can still
    open a historical sealed name during authorized recovery. The directory
    uses the keyring words when neither name is available.
  - The keyring log, the directory entry, and the local key store entry are written
    in one transaction.
  - A key that is not a member, was revoked, or already belongs to a
    keyring here adds nothing. So does a member whose listed signer the
    passkey does not derive.
  - Its vaults open through the keyring's mounts, as for any member.
- Gaps today:
  - A member whose signer was minted before passkey-derived signers existed
    cannot be added this way.
  - A member protected by a passkey-wrapped random app key cannot be added
    this way; its app key and signer stay with its installation.

### Ask to join

- Preconditions:
  - The keyring is locked here, or a device denied an earlier request.
  - The key that asks is fresh: its local keyring has no log, no vaults,
    and no other member, as an invite join requires.
- The key, decided in Rust (`KeyringJoinKey`):
  - **No key unlocked here** (recovery screen): the join waits while the
    device protection gate protects this browser's first key, then asks.
  - **A fresh key is unlocked:** it asks at once.
  - **The key in use belongs to a keyring** (Drive setup): Rust stages a
    new local keyring for the request. Its key ceremony runs as for Add
    keyring, the new keyring is adopted, and its key asks.
  - One join waits at a time; the page's other actions stay disabled.
    Leaving the gate or the ceremony leaves the join and asks nothing.
- Effect:
  - A self-signed `MemberJoinRequested` from that app key is written into the
    keyring's log at the provider. It carries public keys only.
  - A device of the keyring lists the request on its Devices page.
    - **Approve** appends `MemberApproved` with every vault's current DEK
      wrapped to the joiner. Approval for a keyring with a historical
      sealed name retains its authorized delivery to the joiner. A vault
      the approver cannot open refuses the approval.
    - **Deny** appends `MemberJoinDenied`.
  - The listing reads each keyring's log against the keyring in use and
    its key. The standing says whether the request is pending, denied, or
    approved; a per-vault access request no longer counts.
  - **Finish joining** completes when the user lists again; there is no
    polling.
    - Approved: its fresh local keyring takes the keyring's **original** id,
      beside any other keyring here. The log, membership, and DEKs are
      stored locally, the keyring directory is read again, and the page
      follows the keyring as after an invite join.
    - If the request is pending or denied, the action reports that standing.
- Implemented:
  - Rust: `KeyringJoinKey`, `ProviderKeyringJoinRequest`,
    `KeyringJoinAnswer`, `KeyringJoinCompletion`, and the log read's
    `ProviderKeyringJoin`.
  - WASM: `begin_keyring_join`, `request_keyring_join`,
    `approve_keyring_join`, `deny_keyring_join`, and
    `complete_keyring_join`, against the current provider, a Drive account,
    or a local folder.
  - The recovery screen and Drive setup offer **Ask to join** and
    **Finish joining**. The Devices page offers **Approve** and **Deny**.
- Before upload, Rust records the signed request’s event ID on the
  [local directory entry](keyring-vault-architecture.md#local-directory-phase)
  that owns the requesting key. A verified pending or approved request
  also reserves the key. A failed upload or an incomplete listing leaves
  the reservation intact. A denial releases reservations for all of
  this applicant’s requests in the verified log. An older denial cannot
  release a newer request absent from that log. Successful adoption
  clears all reservations on the adopted entry.
- Creating a keyring while waiting uses a separate protected app key and
  signer. The original entry stays available for approval. The user can
  switch back to it and check the same provider without asking again.
  Reloading before the request is sent can still interrupt the key ceremony.

## Presentation

The card follows Nook's matte-steel visual language: tone over borders, one
accent, no pills.

- **Card.** Use one `nk-frame` per keyring. The compact Drive card uses a
  key icon. On other providers, the tile shows a person when the keyring
  opens here or a lock when it is locked.
- **Header.** Show the keyring's words with any available name. Keep the
  standing tag on the recovery screen and the setup tag in setup. Use the
  success tone when the keyring opens. On other providers, show available
  device and vault counts in the header.
- **Site hints.** Show the keyring’s creation date, origin and passkey
  domain where recorded. Keep each vault’s registration site on its
  own row. The hints never change the available actions.
- **Drive details.** The **Vaults** and **Devices** rows start collapsed.
  Show counts where known. Keep the vault list available while the
  keyring is locked. Explain how to reveal the devices without exposing
  individual labels or IDs. Follow the
  [provider listing](auth-providers.md#what-the-provider-already-holds)
  for the details a successful check can reveal.
- **Drive recovery actions.** The first decision Rust allows is the
  primary button. The passkey option leads when available. Put the
  remaining allowed decisions in the overflow menu.
- **Other recovery providers.** Each allowed decision has its own button.
  The first uses the primary style. A passkey, recovery words, or device
  icon indicates the way in. The active action shows a spinner while it
  runs.
- **Checks.** Offer a passkey check on eligible Drive cards. A successful
  check can reveal names and member details for the matching keyring.
  Opening, recovering, or joining the keyring requires its own action.

## Invariants

- No provider credential grants keyring membership or vault decryption.
- Membership is proven by a member app key, re-derived from a passkey or
  approved by a member.
- No operation rewrites another keyring's log or revokes its devices.
- Decision rules and standings are computed in Rust; Svelte renders them.

## Related records

- [Keyring, app keys, passkeys, and vault DEKs](keyring-vault-architecture.md)
- [Login gate and sync providers](auth-providers.md)
- [Keyring control log](../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md)
