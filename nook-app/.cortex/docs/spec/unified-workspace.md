# Unified identity and vault workspace

## Product statement

Identities and vaults share one workspace. An identity is the account: its
own passkey, its vaults, where they are copied, and the devices that open
them. A vault holds items. Vault pages never show identity management, and
identity management never shows a vault's items. There is no separate
Devices & access page, no header vault switcher, and no
Vault/Admin/Onboard/Settings bottom navigation.

In identity management, a **keyring** (Russian «связка ключей») holds the
keys that open its vaults. Code, routes, and these specifications keep
"identity". This browser's own key stays the **device key**, and password
manager imports keep "identities" for their person and address items.

## Pages and routes

- **Identities hub:** `/identities`.
- **Device setup after local vault creation:** `/setup`.
- **Vault (secret list):** `/vault`; `/` and `/app` resolve here.
- **Vault → Import:** `/vault/import`.
- **Identity → Overview:** `/identity`.
- **Identity → Vaults:** `/identity/vaults`; alias `/admin`.
- **Identity → Sync:** `/identity/sync`; alias `/vault/sync`.
- **Identity → Devices:** `/identity/devices`; aliases `/vault/devices` and
  `/onboard`.
- **Identity → Keys:** `/identity/keys`; alias `/devices-access`.
- **Identity → Settings:** `/identity/settings`; alias `/settings`.

- Earlier routes resolve to their current page and the URL is rewritten to the
  canonical path. Query strings and fragments are discarded as before.
- Every route has a static shell alias in Simple, Sentinel, and unified builds
  so hosting serves the app for direct loads.

## Identities hub

- Each identity is a key-tag card: its vault rows, two actions, and a
  compact head. The label and status share one line. The monogram's badge
  shows the key kind, with the key count in its tooltip. The identity's three
  words follow, marked # and explained in their tooltip: every device of the
  identity shows the same words.
- Status is projected from the identity directory: **Unlocked** (the current
  identity with its device key unlocked, with or without an open vault),
  **Locked** (current identity), **Not active here** (stored on this
  browser), or **Other installation**.
- Lock and Unlock act on the identity, never on a vault. **Unlock** asks for
  this device's passkey (or, for an identity protected by a PIN, shows a PIN
  field on the card) and leaves the hub with the card unlocked; **Lock**
  locks it again. A vault row opens that vault (asking for the passkey first
  when the identity is locked). **Use identity** makes a not-active identity
  this browser's own and unlocks it with its passkey. **Manage** unlocks if
  needed and opens the identity's Overview.
- A locked card has no separate unlock panel; a running Sentinel quorum ceremony is the only
  panel the hub shows for unlocking.
- When this browser lost an identity's key, the vaults it still stores keep
  opening from their rows (which starts key recovery). Local vaults no card lists, or every local vault when the
  identity directory cannot be read, are listed on their own so they always
  open.
- **New vault** on the current identity's card only creates a vault for it.
  **New identity** starts the new-identity flow (below). Beside it, a
  quieter **Check access** opens the check of which identity a passkey
  opens, and **Recover keyring** opens [recovery](#recovery); the header
  carries no such button.
- A browser extension asking to connect is answered beside the current
  identity's card, never on a page of its own. While locked, that panel
  unlocks the identity; once unlocked, the approval itself (the extension
  device and the access it asks for, with Approve and Cancel) takes its
  place, and either answer leaves the hub as it is. Both steps draw what the
  extension joins (Extension → keyring → all its vaults) instead of a
  sentence, list the access as one tile per permission, and fold the
  extension's public keys under its fingerprint. The extension always joins
  the keyring as an app with its own key, never one vault alone.
- A locked identity never opens the old Keys page; the URL is kept and
  unlocking resumes it.

### First run

Simple and unified open with **Keys, not accounts**. Beside the heading,
**How Nook works** expands in place. It explains that each device opens its
encrypted vault offline. Only authorized devices can open it. Online,
devices exchange encrypted changes through storage the user chooses.

The diagram labels the current device **My device**, the cloud **My cloud**,
and the destination **My other devices**. Locked portrait pictograms represent
encrypted copies. Three dots lead from the first destination device to a muted
additional device to show that more devices can join. The three sender pictograms, captions and numbered steps share three equal
columns. The pointer and action-divider highlight sit at the center of the current column.
The welcome screen shows the shared device diagram above two equally prominent
actions. **Create a new vault** opens device protection at step 01.
**Open an existing vault** opens the invite and backup choices at step 04.
Choosing a path reveals its progress list. The sender’s list ends at 03.

1. **Set up my device.** The user protects the device and confirms the
   suggested name **Citadel** or enters their own vault name. The local progress rail tracks **Protect device**,
   **Create vault**, and **Device ready**. Protection and creation stay current
   while their real operations run. **Back** from naming shows the completed protection and preserves the draft name. From **Device ready**, **Back** lets the user correct the name of the same saved vault.
   The saved offline copy completes step 01. **Set up cloud sync** starts step 02 and explains how the
   devices the user adds can sync encrypted changes through their cloud. **Open on this device only** opens
   the local secret list, where the user can choose cloud setup later.
2. **Cloud sync.** The action area pairs the vault with the services that
   can carry its invitations. These can include Google Drive, iCloud,
   GitHub and S3-compatible storage. Selecting a service opens its
   connection flow. Choosing a new Google Drive connection opens Google sign-in.
   Returning to Drive with a current grant for this vault opens the account’s
   inventory, where **Change account** remains available. Before writing, Nook
   lists the identities and vaults visible
   in the selected account, repository, bucket or existing share. Access and
   recovery actions apply to the selected keyring. Its vaults are listed for
   reference. **Use this keyring** connects the selected cloud to the locally
   authorized keyring and takes the user to step 03 for that keyring. Generating
   an invitation is a separate action. The chosen row shows **Opening keyring…**
   until the next screen takes over. That screen reports passkey verification, cloud
   connection or invitation form preparation while each operation is running. A foreign keyring offers **Request to
   join** when approval is available. The **Choose an existing keyring**
   list starts collapsed. Each row shows its public three-word identifier. Opening
   the row shows its membership action and read-only vault list. A single vault
   is shown directly beside the action on wide screens; empty and multi-vault
   keyrings show a count.
   Each entry shows its available name or a localized vault label and short ID,
   along with relevant access information. Browsing
   leaves both the cloud location and the local vault untouched. An iCloud
   account without an addressed share can create a new share or open a
   separately received invitation. When GitHub cannot locate a repository, the user
   may create a private one and inspect it before syncing. When keyrings are
   available, an **or** separates their list from the **Create new keyring** action.
   **Sync {vault} with my keyring** reconnects the named vault when the cloud contains its keyring log and its ID matches the signed local member.
   A legacy vault file that references this keyring without a log offers **Connect my keyring**.
   Empty locations and unaddressed iCloud shares offer a single path. A failed
   operation can retry the saved connection.
   Returning to the picker keeps successful connections selected. The
   picker’s **Back** returns to the local vault choices before the first sync.
   Before a compatible cloud connection completes its first sync, the guide shows
   the local-only status. After sync, a count appears when signed membership
   confirms at least two devices.
3. **Generate invite link.** The form names the selected vault or keyring.
   For shared storage, choose a writable account for the other device, even
   when only one qualifies. Other storage skips the recipient row. Cloud and
   credential settings remain editable until the invitation is issued.
   In **QR code or join link**, Nook defaults to four random words joined by
   hyphens. Optionally, open **Customize passphrase** to regenerate the words
   or enter a custom phrase. Choose **Generate invite link**.
   Step three then reads **Link ready**. In the same panel, **Continue on
   your other device** shows a full-width QR code with a four-module white
   margin. **Copy join link** and **Show join link** appear below it. If the
   URL is too long for a QR code, use the link. If copying fails, Nook selects
   the URL for manual copying. The read-only **One-time passphrase** appears
   immediately below the link actions with its own **Copy** button. Share it
   separately from the link. The device count increases when the other device
   joins. The completed setup offers **Open vault**.

The receiver heading **First device 01–03 → This device 04–05** also appears
on direct invitation URLs. The chooser offers **Use invite link** and **Use cloud or backup folder**.
Both routes share one action area below stages 04 and 05. Step 04 aligns with **My device**, the receiver. Step 05 aligns with **My cloud**, the source for syncing an authorized vault to this device.
**Back** returns to first-time setup and restores focus to its entry link.
Opening an invitation URL goes straight to the [join flow](#join-add-this-device).
The user can choose their sync cloud or a local backup folder. [Recovery](#recovery) uses the chosen storage location’s [identity decisions](../../../nook-platform/.cortex/docs/architecture/provider-identity-decisions.md).

After local vault creation, setup continues at `/setup`. The **Vaults**
header link opens the identities hub at `/identities`, where users manage
their vaults. Reloading `/identities` keeps the management page. Reloading
or revisiting `/setup` resumes the guide from the vault's current state.

**Check access** on the identities hub opens the standalone passkey
diagnostic. The diagnostic is also available in storage settings.

### Join (add this device)

The sender’s stepper ends at **03**. When an invite opens in a fresh
browser, **Set up this device** starts step **04**. Choose how to protect
this installation before entering the invite passphrase.

- **Add as a new device** uses a saved Nook passkey to protect a new,
  random device key. Joining adds a separate device to the keyring.
  Clearing browser data deletes that key. The synced passkey alone cannot
  restore it.
- **Restore an existing device** uses a synced passkey to recreate a
  device key previously derived from it. Restoring that member keeps its
  existing access and device count.
- **Create passkey** registers a new passkey for this installation.

A configured browser uses its existing device key. The receiver shows
two milestones.

- **04 · Connect this device.** The receiver diagram describes the invitation source when known. The user protects this device, unlocks the invitation
  with its one-time passphrase, and connects the cloud account or key the
  grant specifies. A malformed link stays at 04 and offers another attempt.
  Backup discovery, passkey or recovery-word verification, and pending access
  requests also belong to 04. Admission comes from the signed identity log.
  Users can retry a wrong passphrase or cloud authorization. Rust checks expiry and
  prior use during admission. An unusable invitation needs a new link.
- **05 · Sync vault.** A signed grant for a vault on this installation
  lets the user sync that vault to this device. When several vaults are available the user
  chooses one. The guide shows progress while it saves an edited device name
  and retrieves the selected vault’s encrypted records into local storage.
  **Vault ready** requires a completed transfer and the selected vault in
  the device’s local catalog, or an already-held copy. The user can then open it offline after unlocking.
  A failed sync can retry the same vault. After a reload, the user can
  unlock the hub to open a granted vault.

### Recovery

Choose the cloud or folder that holds the backup and verify access with a synced
passkey, recovery words, or approval from a connected device. Discovery
keeps the receiver at 04. A signed grant for this installation unlocks
the explicit offline save in 05.
[Identity recovery architecture](../../../nook-platform/.cortex/docs/architecture/identity-vault-architecture.md#recover-a-keyring-from-a-sync-provider)

### New identity

The new-identity flow opens above the workspace or locked screen because
adopting the identity ends the current session midway. After **Name** and
**Key**, “*identity* is ready” offers to name a first vault or choose Later. Key is one centred column like the
Passkey step: a short title, one line that each identity has its own
passkey, the diagram Your passkey → *identity* → Your vaults, and Create
new passkey.

On a fresh device, **Protect your vault** shows **Authenticate** first for people
who already have a Nook passkey. The full-width **Create passkey** disclosure below it opens the device
protection mode and credential name. **Authenticate** stays available while the
form is open. Submitting the outlined creation action starts browser registration.
Closing the disclosure returns focus to its label. The receiving device opens
its own enrollment form and can cancel back to its passkey choices.

## Vault page

- The page band shows the vault's name with Import and the browser extension
  control. The extension fills passwords from vaults, so it lives here:
  **Install extension** when it is missing, **Use with extension** when it
  is installed but this vault is not connected (it serves several vaults),
  and an **Extension** tag once it is. There is no identity button on the
  vault page.
- When another device asks to join the identity, a banner above the list
  names it with Approve, a link to Devices, and a refresh.
- A search field, type chips, the item count, and Add sit above a two-pane
  list: items on the left, the selected item's detail sheet on the right. On
  phones the sheet opens under its row. Selecting another item seals the
  previous one again.
- The detail sheet shows each field as a slot. Secret slots stay sealed
  (hatched, masked) until Reveal; revealed passwords and API keys show a
  strength estimate computed by nook-core from length and character mix.

## Identity management

- The rail runs down the left (a bottom bar on phones): the identity on top
  (it opens the hub), then **Overview**, then the identity's parts (**Vaults**,
  **Sync**, **Devices**), then **Security** (**Keys**),
  then **Settings**. Sync shows a dot while the identity is kept only here;
  Devices shows the pending join count or a dot when a second device is the
  next step.
- **Overview** reads the identity as one system. A header carries the
  identity (monogram, name, fingerprint) and its protection ladder, *Only in
  this browser → Copy kept → On several devices*, from nook-core's identity
  health, with the single next step. Below it, three linked tiles in the
  order things flow: Vaults (what it holds) *copied to* Sync (where it is
  copied) *opens on* Devices (where it opens), each with a count, a short list
  and its main action; Add a device waits for a cloud provider. A quiet
  security strip links Keys.
- **Vaults** creates, renames, and switches the identity's vaults.
- **Sync** mounts providers on the identity. The provider list shows each
  provider once; mounts recorded on the identity but not connected here are
  a warning. Adding a provider shows no description: the page title names
  the task, and the sign-in step draws This device → the provider ← Your
  other devices above its sign-in button, with one line that the sign-in
  stays in this browser. Connect & sync does not draw it again.
  - S3-compatible storage is one step, **Connect & sync**. It lists no
    identities and syncs the identity in use.
- **Devices** lists the identity's apps (rename, revoke), approves or denies
  join requests, syncs the identity log, and creates invites (Add an app,
  with the same diagram as the join screen, this device filled in).
- **Keys** says what unlocks the identity, one fact per key: how many keys
  and whether that is enough (Add a device when there is only one), then each key with the app it unlocks, where it is kept and
  when it was last used; identifiers sit behind Details. Rename stays for
  this browser's passkey.
- Devices and Sync act on the identity. They need the identity's app key
  unlocked, not an open vault.
- An identity with no vault is managed the same way. Unlocked, its card's
  Identity row opens its overview; Sync, Devices, Add a device, Keys, and
  Settings open in place of the hub with no vault open, and Back returns to
  the overview. Vaults offers New vault on the card. A provider added there
  is saved and receives the identity's log; the provider's identity list
  treats the identity as the one in use, as it does with a vault open.
  Looking at these pages never creates the identity's log: connecting a
  provider or inviting a device does. Once a provider is added, setup ends
  on the hub with one line that the identity is set up and synced; a vault
  the identity holds that this browser does not opens its panel there.
- A vault of the unlocked identity that this browser does not hold opens
  from its panel: **Open** brings it from the identity's sync provider with
  the key the identity granted this browser. The hub shows no separate
  "joined" banner.
- Every vault belongs to exactly one identity. Cards list a vault under the
  identity with a verified access record for it (the current identity first
  when several claim it), and local vaults no identity has opened yet under
  the current identity.
- Back on a management page returns to the page management was entered from
  (the vault or the hub).
- Locking from the header keeps the current route so unlocking resumes it.

## Shell

- The identities hero (live ciphertext, caret, decrypting title) appears only
  on the hub. Every unlocked page shares one framed sheet; nothing inside it
  is a separate card.
- The right column stacks a page band (title, session tag, page actions), the
  scrolling page, and the status line, divided by hairlines.

## Visual language

- Shapes carry roles: key-tag frames for identity cards, tab frames for the
  hero and the access gate's page bar, sheet frames for setup panels, dialogs,
  and the secret detail, nick frames for slots; lists and bands stay square.
  Filters and method choices are monospace chips; the vault's type filter is
  one outlined track.
- Status uses monospace tags with a dot or icon, never coloured pills.
- The first-run guide keeps its three steps below the device diagram. The
  new-identity flow keeps its step bar and labelled Back link.
- Live ciphertext is decorative, `aria-hidden`, and stops for reduced motion
  and hidden tabs.

## Related records

- [devices-and-access.md](devices-and-access.md)
- [password-manager.md](password-manager.md)
- [browser-extension.md](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md)
