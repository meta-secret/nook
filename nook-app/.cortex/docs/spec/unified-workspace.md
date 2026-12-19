# Unified keyring and vault workspace

## Product statement

Keyrings and vaults share one workspace. A keyring groups its keys, vaults,
sync providers and devices. A vault holds items. Keep the vault's items
separate from keyring management. The [phone workspace](#phone-workspace)
groups the same destinations into four tabs.

Use **keyring** (Russian «связка ключей») for the
[logical account](../../../nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md#normative-vocabulary).
Keep published routes such as `/identities`. This browser's own key stays
the **device key**. Password manager imports keep "identities" for person
and address items.

## Pages and routes

- **Keyrings hub:** `/identities`.
- **Device setup:** `/setup`.
- **Vault (secret list):** `/vault`; `/` and `/app` resolve here.
- **Vault → Import:** `/vault/import`.
- **Keyring → Overview:** `/identity`.
- **Keyring → Vaults:** `/identity/vaults`; alias `/admin`.
- **Keyring → Sync:** `/identity/sync`; alias `/vault/sync`.
- **Keyring → Devices:** `/identity/devices`; aliases `/vault/devices` and
  `/onboard`.
- **Keyring → Keys:** `/identity/keys`; alias `/devices-access`.
- **Keyring → Settings:** `/identity/settings`; alias `/settings`.

- Earlier routes resolve to their current page and the URL is rewritten to the
  canonical path. Query strings and fragments are discarded as before.
- Every route has a static shell alias in Simple, Sentinel, and unified builds
  so hosting serves the app for direct loads.

## Phone workspace

Below 48rem, open **Secrets** when local setup finishes with an unlocked
vault. Show the active vault name and **Lock** in one header. Use the
same vault terminology on unlock and in the switcher. Keep “keyring”
out of these everyday controls. Explain shared access in **Keys** when
needed. Lock still protects every vault that uses those keys.

In the unlocked workspace with multiple available vaults, label the
header action **Switch vault**
and the chooser **Choose a vault**. Identify the active vault. With only
one available vault, use **More options**. Distinguish these choices
before the user acts.

- **New vault** adds a vault using the current keys.
- Creating a vault with separate keys starts [new keyring setup](#new-keyring).
  Explain that it has its own unlock method.
- Joining an existing vault starts the invitation or [recovery](#recovery)
  flow. Switching to a vault with different keys still requires the
  existing authorization checks.

Keep four labelled tabs above the bottom safe area.

- **Secrets** lets the user switch vaults, search, add a secret and
  import items. When this browser holds the only copy, show a short
  warning that leads to **Sync**.
- **Sync** shows where copies exist, which devices have access and the
  next step to connect a provider or add a device.
- **Keys** identifies the actual unlock method on this browser and
  offers access checks and key enrollment.
- **More** groups vault creation and renaming, language, theme, help,
  versions, logs and legal links. Clearing browser data requires a
  separate confirmation with initial focus on **Cancel**.

Apply [mobile navigation rules](../../../../.cortex/teams/web-dev/dynamic-skills/ui-design-skills.md#no-modals-on-mobile)
to the chooser, unlock and all four tabs. Short choices can expand
inline. Editing a secret or inviting a device replaces the tab content
and navigation with a full page. The dotted **Back** button restores
the originating page and focus. Keep destructive confirmations explicit
and preserve native passkey prompts.

Locking or changing keyrings closes the previous keyring's tasks.
Resizing preserves the active task and the
[vault's privacy rules](#vault-page). At desktop widths keep the
keyring hub, rail and vault layout.

## Keyrings hub

- The hub shows one keyring card. **Switch keyring** on the card
  expands a list with status and three-word identifiers. On small screens
  the chevron keeps the same accessible name. An ID distinguishes
  keyrings when the words are missing or two names and identifiers match.
  Choosing a keyring closes the list. Escape closes it and returns focus
  to the button.
- Selecting another local keyring starts its unlock flow. Selecting
  **Other installation** previews that card without changing the
  active session. Select the active keyring to leave the preview.
- The selected card groups its vaults and actions under the name, status,
  and three-word identifier. The badge on the monogram shows the key kind.
  Rust reports that kind from the key this browser stores: a passkey, a
  device passphrase or none here. The badge icon, its key summary and the
  overview's key details all name that kind.
- Status is projected from the keyring directory: **Unlocked** (the current
  keyring with its device key unlocked, with or without an open vault),
  **Locked** (current keyring), **Not active here** (stored on this
  browser), or **Other installation**.
- Lock and Unlock act on the keyring, never on a vault. **Unlock** asks for
  this device's passkey and leaves the card unlocked. **Lock**
  locks it again. A vault row opens that vault (asking for the passkey first
  when the keyring is locked). **Manage** unlocks if
  needed and opens the keyring's Overview.
- A locked card has no separate unlock panel; a running Sentinel quorum ceremony is the only
  panel the hub shows for unlocking.
- When this browser lost a keyring's key, the vaults it still stores keep
  opening from their rows (which starts key recovery). Local vaults no card lists, or every local vault when the
  keyring directory cannot be read, are listed on their own so they always
  open.
- **New vault** adds a vault to the active keyring. Even with one
  keyring, **Switch keyring** offers **Create keyring** for a
  [new keyring](#new-keyring) and **Join keyring** for
  [recovery](#recovery). **Check access** checks which keyring a
  passkey opens.
- A browser extension asking to connect is answered beside the current
  keyring's card, never on a page of its own. While locked, that panel
  unlocks the keyring; once unlocked, the approval itself (the extension
  device and the access it asks for, with Approve and Cancel) takes its
  place, and either answer leaves the hub as it is. Both steps draw what the
  extension joins (Extension → keyring → all its vaults) instead of a
  sentence, list the access as one tile per permission, and fold the
  extension's public keys under its fingerprint. The extension always joins
  the keyring as an app with its own key, never one vault alone.
- A locked keyring never opens the old Keys page; the URL is kept and
  unlocking resumes it.

### Returning device unlock

- On a locked phone with one selected vault, show only **Unlock** in the
  action area. Never put **More options** beneath it. With several available
  vaults, offer **Switch vault** alongside **Unlock**. If there is no
  selection, ask the user to **Choose a vault** before unlocking.
- Keep the chooser for switching only. Preserve inactive keys, remote
  vaults and pending requests with their existing access restrictions.
  Choosing a vault never grants access or starts authentication.
- Offer **Recover from a backup** directly in the existing header ellipsis
  menu. Put **Set up separate keys** under **Advanced options** in that
  same menu. Keep both routes out of the chooser and the unlock action area.
- Follow the [mobile navigation rules](../../../../.cortex/teams/web-dev/dynamic-skills/ui-design-skills.md#no-modals-on-mobile).
  Move keyboard focus into the chooser or task. The dotted **Back** button
  restores focus to its launcher. After a selection, focus **Unlock**.
- When guided unlock shows the [architecture diagram](#architecture-diagram),
  match its width to the welcome diagram.
  Keep the diagram monochrome in both themes. Use the theme’s neutral
  foreground (off-white in dark mode) for the **My device** icon and
  label. Show the generic cloud and other devices in muted gray.
  Keep the diagram static and read-only at every width. Omit
  controls, provider details, device metadata and animation. Rendering
  the diagram requires no additional data reads.
- On phones, group the heading and **Unlock** action near the bottom
  safe area. Let short screens scroll and adapt the group to the available
  desktop space. Omit the extra device pictogram beside the heading.
- Give **Unlock** the [primary setup button style](#visual-language).
  Keep its default, hover and focus states neutral in both themes.
- Show the fingerprint icon only for passkey unlock. Preserve device passphrase
  entry, discovery, retry, idle and busy states. Opening the screen or
  focusing the button never
  starts authentication. Prevent repeated submissions while busy.

### Architecture diagram

Whenever the **My device** → **My cloud** → **My other devices** diagram
appears, center the localized **Keys, not accounts** title (`FirstRunTitle`)
once above it. Apply this to welcome, nested setup, connection and provider
progress, joining, receiving and guided unlock. Keep the utilities menu
on the right on desktop without shifting the title. On phones, keep the
menu in the compact header.

Preserve each task's accessible heading and focus target. Add no extra
copy. Screens without this diagram, including plain unlock, retain their
own headings.

### First run

Simple and unified open with **Keys, not accounts**. Each device opens its encrypted vault
offline. Only authorized devices can open it. Online, devices exchange
encrypted changes through storage the user chooses.

- On compact screens, use a slim branded header with one menu for utilities.
  Keep the Nook emblem in the header. Use the [architecture diagram](#architecture-diagram)
  in place of the large logo. It shows
  how Nook connects devices through storage the user controls.
- On phones, place the title 24 CSS pixels below the header. Match the diagram’s
  width to the vault actions. Use that space for larger device and cloud
  icons with generous spacing around each caption. Keep every connector
  visible and every caption legible down to 320 CSS pixels.
- On phones, keep device illustrations and captions static across welcome,
  setup and receiving. Omit device disclosure buttons, chevrons, hover
  effects, focus stops, the diagram’s **How it works** question mark and
  all diagram help panels. Preserve the active step and keep the cloud
  preview switch interactive wherever available.
- Desktop retains its diagram disclosures. When resizing to phone width,
  close any open diagram panel. If focus would disappear, move it to a
  visible control in the same step.
- On phones, replace **How Nook works** with three rows between the
  diagram and the vault actions. Align the
  mint icons in one column without
  a dotted line. Give each row a bold title with muted text beneath it.
  - Fingerprint — **Passwordless authentication**
    “Use a passkey with your fingerprint, face, or device PIN. No password to remember.”
  - Device — **Your devices hold the keys**
    “Your passwords and secrets live on your devices. No login required.”
  - Lock — **Encrypted before sync**
    “Your vault is encrypted before it leaves your browser.”
- On the phone welcome screen, move the footer links into the existing
  tools menu and remove the footer. Use a horizontal ellipsis button named
  **More options**. Keep the existing tools above a separator. Group
  **About**, **Privacy**, **Terms** and **GitHub** below it. Preserve the
  extension’s link restrictions. Keep the desktop footer unchanged.
- On phones, group the vault actions just above the bottom safe area
  within easy thumb reach. Leave extra vertical space above the whole group.
  On short screens or when a panel expands, let the page scroll naturally
  so every control stays reachable.
- On desktop, keep **How Nook works** beside the heading. It toggles only
  the extra explanation. Keep the disclosure keyboard accessible and expose
  its expanded state to assistive technology. The interactive diagram and
  utilities stay visible above the compact controls. Both layouts share one flow.

The diagram labels the current device **My device**, the cloud **My cloud**,
and the destination **My other devices**. Locked portrait pictograms represent
encrypted copies. Three dots lead from the first destination device to a muted
additional device to show that more devices can join. Keep all three nodes
visible when joining. Align the sender pictograms, captions and numbered
steps in three equal columns.

The shared setup diagram follows the current task, including after **Back**.
Mark exactly one node with `aria-current="step"`. Use a strong neutral
foreground and a visible cue independent of color. Keep the other icons
and captions muted and legible. Leave unlock and help diagrams unchanged.

- **My device** covers the initial welcome, local extension setup, device
  protection, unlock, vault review and readiness, and saving offline.
- **My cloud** covers the vault sync decision, storage configuration,
  provider selection and connection (including Drive invitations),
  cloud vault naming, backup recovery and vault sync.
- **My other devices** covers **Open your vault**, invitation links and
  passphrases, and adding a device through completion.

The welcome screen includes device protection even when setup opens from
the extension. Opening the screen never starts a passkey prompt. Cancellation
leaves the choices available without assuming a missing passkey or prompting
again. Follow [device passkey enrollment](devices-and-access.md#device-passkey-enrollment).

- Match the keyboard order to the visual order of the welcome actions.
- On desktop, place the localized level-two heading
  **Passwordless authentication** in the **Keys, not accounts** panel below
  the device and encryption explanations. Show “No password to remember.”
  on the first line below it. On the next line, show
  “Use a passkey with your fingerprint, face, or device PIN.” Keep this
  guidance above the actions.
- **Create my vault** is the solid primary button. Show the fingerprint
  icon only on an unprotected device.
  Keep its label on one line without a subtitle. In the initial state, use
  `aria-describedby="passwordless-login-hint"` to reference the explanation.
  On an unprotected device, activation starts passkey registration. Keep the
  button 56 CSS pixels tall.
- Place a transparent horizontal action bar 10–12 CSS pixels below the
  primary button. Give each action an independent hit area at least 48 CSS
  pixels tall. Center a short, thin vertical divider between the actions.
  Omit other borders, boxes and the “or” separator.
- Place a muted neutral 17–18 pixel icon inline to the left of each medium-weight
  14–15 pixel label. Size columns to their content. Balance wrapped labels
  on narrow screens, including in Russian. Keep hover feedback subtle and
  keyboard focus easy to see.
- **Already have Nook?** opens **Open your vault**. On a fresh browser,
  offer **Use existing passkey**, then invitation access where supported
  and recovery from a cloud or backup folder. Only selecting the passkey
  action starts authentication. Using a saved passkey can protect a new vault.
- **Set up a passphrase** opens device passphrase setup directly from the
  welcome action bar where supported. **More options**
  opens the browser utilities menu.
- On phones and desktops, keep the diagram and hide the welcome benefits
  while the returning choices or device passphrase setup are open.
  Render these inline and allow scrolling above the phone safe area.
- Place the shared [Back button](#setup-after-welcome) above the localized
  heading. Give each returning action a short title and description.
- Move focus into the group. Keep the normal page tab order without trapping
  focus. **Back** restores the welcome actions and returns focus to the
  launcher. Cancelling passphrase setup returns focus to **Set up a
  passphrase**. Keep authentication errors visible.
- Only when passkey creation on this screen returns the typed `NotAllowed`
  result, show the status “Passkey setup didn’t finish.” Change the primary
  action to **Try again**. Move **Use existing passkey** out of the group
  so it appears once as a visible button. Wait for the user to choose an
  action before prompting again. The result establishes neither cancellation
  nor the absence of a passkey. Other errors and controls stay unchanged.
- On a fresh browser, after **Already have Nook?** → **Use existing
  passkey** reaches the sync choice, **Back** returns to the full welcome
  screen. The fingerprint **Create my vault** starts new passkey registration,
  **Already have Nook?** reopens the returning choices, and **Set up a
  passphrase** starts passphrase setup. Wait for an explicit choice.
  Returning never prompts for authentication or deletes existing user data.
- Keep protection intact for a newly registered passkey or an established
  provisional keyring. In that flow, **Back** from the sync choice shows
  the plus-icon **Create my vault** and **Already have Nook?**. Creating
  resumes setup without registering another passkey or authenticating again.

### Setup after welcome

- **Back** from local naming or cloud selection returns to **Vault sync**.
  **Back** from **Vault sync** returns to extension setup if it came first.
  Keep the **Keyrings** exit for established keyrings. From the ready
  screen, **Back** opens the editable name review. **Back** from that
  review returns to **Keyrings**.
- On phones, reuse the compact Nook header with the **More options**
  ellipsis and footer links in its menu. Omit the separate footer.
- Keep the full-width device diagram below its title. Wherever a nested setup
  step offers **Back**, show a left arrow and the visible localized label
  in one target at least 44 CSS pixels tall. Align it with the left edge
  of the content below the diagram. Give the task heading its own line
  beneath it. Keep this order as the layout adapts to desktop widths.
- Expose stage and step progress to screen readers without repeating
  titles, counts or check marks above the task. Keep meaningful status,
  busy indicators and choices such as retry and skip visible. Keep account
  and provider switching separate from **Back**.
- Use flat monochrome setup controls and cards with 4px corners. Preserve
  provider logo colors. Omit table lines and dashed boxes. Reserve the
  **or** divider for the storage choice.
  Let long forms and short screens scroll naturally so the last action
  clears the safe area.

1. **Set up my device.** After device protection succeeds, the progress
   indicator moves from **Protect device** to **Vault sync**.
   The device key is ready. No vault or keyring has been created yet.
   Place **Back** below the diagram, followed by the left-aligned heading
   **Set up cloud sync?** and two full-width actions. Center the localized
   word **or** between the actions in a separator 48 CSS pixels tall.
   - **Sync with my cloud** is the filled primary action. Place a compact
     **Recommended** badge beside the label. Show
     “Sync your encrypted vault across devices.” beneath its label and a
     trailing chevron. Continue to provider selection without asking for
     a vault name.
   - **Create vault without sync** has a 2px dotted outline.
     Show “You can add sync later.” beneath its label. Inset the warning
     “All your vault data is in this browser. Clearing Nook’s site data deletes your only copy.”
     within the action and include it in the accessible description.
     Choosing this action creates the local vault immediately. Users can
     add sync later from **Sync**.
2. **Cloud sync.** Choose Google Drive, iCloud, GitHub or S3-compatible
   storage. Selecting Google Drive starts sign-in. A current grant opens
   the account’s inventory with **Change account** available. Nook lists
   keyrings in the chosen location before creating anything there.
   - If the Drive listing fails, setup shows the error. It never shows
     an empty location or offers to create or connect a keyring from
     that failed listing.
   - **Choose an existing keyring.** Compare the
     [site and passkey hints](devices-and-access.md#recognizing-a-keyring-in-a-backup)
     beside the keyring’s creation date when available. Expand a row
     to inspect its vaults. **Open** finishes joining when the signed log
     confirms membership or approval. **Request to join** asks a member
     for access. Neither action creates a vault.
   - Show **Access not checked** for an unchecked row. If the signed log
     shows this device's key is not a member and a request is available,
     show one notice for all such rows. Clearing site data removes the
     browser's keys. The same passkey alone cannot recreate a lost
     [High security key](devices-and-access.md#device-passkey-enrollment).
     Explain how to approve the request on a device that still has access.
     Offer recovery words only for keyrings with that recovery option.
   - **Create new keyring** stays available as a separate action while a request
     is pending. Name the first vault (default **citadel**) and choose
     **Create vault & sync**. Confirm the passkey when
     prompted to protect the separate keyring. **Back** from the name
     form leaves the request intact. Even an empty location requires
     explicit creation.
   - To return later, open **Switch keyring** in the hub and choose
     **Pending join**. Unlock it, select **Continue setup** and return
     to the same cloud location. Expand the original keyring. **Check
     join request** collects approval without sending a new request.
     If the listing already shows access, choose **Open**.
     Both keyrings remain available separately in the switcher.
   - Once the chosen keyring is connected, the guide advances to 03.
     Opening a vault and issuing an invitation are separate actions.
     The selected row shows **Opening keyring…** while the next screen
     loads. That screen reports passkey verification, cloud connection
     or invitation form preparation as each operation runs. Failed
     connections can be retried.
   - Each vault row shows the available name or a localized vault label
     and short ID. Show its registration site when recorded.
     A single vault appears beside the action on wide
     screens. Empty and multi-vault keyrings show a count.
   - An unaddressed iCloud account can create a share or use a received
     invitation. If GitHub cannot find a repository, the user can create
     a private one and inspect it before syncing.
   - When adding sync to a vault already on this device, **Sync {vault}
     with my keyring** reconnects a matching signed local member. For an
     active local member, a matching reference without a readable keyring
     log offers **Connect my keyring**. The reference alone cannot establish
     membership or authorize an import. The device count appears once signed membership
     confirms at least two devices.
3. **Invite another device (optional).** Before choosing a recipient,
   **Skip and open vault** returns to the open vault. After adopting a
   keyring, **Skip and go to dashboard** opens the keyring dashboard.
   Both actions finish setup without issuing an invitation.
   Check the selected keyring before continuing.
   - **Add my device** is the Google Drive default. Show the signed-in
     account. Save a [private invitation](../../../nook-platform/.cortex/docs/architecture/auth-providers.md#private-drive-invitations)
     for that account. Omit the previous-invitation disclosure and its
     explanation. Keep the existing Drive replacement and cleanup rules.
     Show **Invite ready** and **On your other device** together on the
     sender. Display three numbered steps immediately.
     1. **Open Nook.** When `getJoinAddress` supplies a public address,
        display it with **Copy address** and a QR code. Both use only
        that HTTPS address ending in `/join` under the app's mount.
        Exclude credentials, account details, invitation material, query
        and fragment. On localhost or without a safe address, show
        **Already have Nook?** → **Join with an invitation** instead.
        Omit the address, its copy button and the public QR code.
     2. **Sign in with Google.** Show the same account used for the invite.
     3. **Enter this invite code.** Show the five words as one hyphenated
        string. **Copy** preserves that exact code.

     Ask the sender to keep the screen open until the other device joins.
     Place the ellipsis beside the exit action. Expand **Private QR code or link**
     and **Make a new invite** inline. Only an explicit choice
     to view the private join link or QR code reveals invitation material
     in a link or QR code. Opening the menu never issues a new invite.

     **Back to vault** returns to the active vault. Without an active vault,
     **Done** returns to the previous keyring page. Both exits clear the
     sender's temporary invitation state, including the words. Neither
     exit confirms a join. Show success only after verified admission.
   - **Share with someone** asks for another Google account. Select a
     writable account or enter an email address. Confirm the
     [scope of access](../../../nook-platform/.cortex/docs/architecture/auth-providers.md#authorized-accounts)
     before granting access or generating the QR code and link.
   - For iCloud, select a writable participant. Other providers skip the
     account choice.

   For manual invitations on other providers, Nook suggests four random
   words. **Customize passphrase** lets the sender regenerate the words
   or enter a custom phrase. Choose **Generate invite link**.
   Step three then reads **Link ready**. In the same panel, **Continue on
   your other device** shows a full-width QR code with a four-module white
   margin. **Copy join link** and **Show join link** appear below it. If the
   URL is too long for a QR code, use the link. If copying fails, Nook selects
   the URL for manual copying. The read-only **Invite code** appears
   immediately below the link actions with its own **Copy** button. Share it
   separately from the link. The device count increases when the other device
   joins. The completed setup offers **Open vault**.

Expose **First device 01–03 → This device 04–05** to screen readers only,
including on direct invitation URLs. For a private invitation, connect Google Drive
with the account shown on the first device. Nook looks for the invitation during this action.
Protect this installation with a passkey before redeeming it.
For private Drive invitations, accept spaces or hyphens between words.
The link and backup choices remain available. Step 04 connects this device.
Step 05 syncs an authorized vault from the chosen storage location.
**Back** from an invitation or recovery flow started here returns to the
**Open your vault** group. Restore focus to the card that opened the flow.
Opening an invitation URL goes straight to the [join flow](#join-add-this-device).
The user can choose their sync cloud or a local backup folder. [Recovery](#recovery) uses the chosen storage location’s [keyring decisions](../../../nook-platform/.cortex/docs/architecture/provider-keyring-decisions.md).

The setup guide lives at `/setup`. The **Vaults** header link opens the
keyrings hub at `/identities`. Returning to the hub keeps setup separate
from managing an existing keyring.

**Check access** on the keyrings hub opens the standalone passkey
diagnostic. The diagnostic is also available in storage settings.

### Generated phrases in the web app

Display each Nook-generated invite code, device passphrase and recovery
phrase as one hyphenated string. Allow wrapping without numbering the
words or splitting them into separate controls. Keep accepting spaces
where the entry form supports them. Keep **Copy** for invite codes only.
Leave device and recovery phrase clipboard behavior unchanged.

This display rule excludes custom secrets and BIP39 phrases. Preserve
the existing authentication, protocol and storage formats.

### Join (add this device)

The sender’s stepper ends at **03**. When an invite opens in a fresh
browser, **Set up this device** starts step **04**. Choose how to protect
this installation before entering the invite code.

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
  with its invite code, and connects the cloud account or key the
  grant specifies. A malformed link stays at 04 and offers another attempt.
  Backup discovery, passkey or recovery-word verification, and pending access
  requests also belong to 04. Admission comes from the signed keyring log.
  Users can retry a wrong passphrase or cloud authorization. Rust checks expiry and
  prior use during admission. An expired or redeemed invitation requires a new one.
- **05 · Sync vault.** A signed grant for a vault on this installation
  lets the user sync that vault to this device. When several vaults are available the user
  chooses one. The guide shows progress while it saves an edited device name
  and retrieves the selected vault’s encrypted records into local storage.
  **Vault ready** requires a completed transfer and the selected vault in
  the device’s local catalog, or an already-held copy. The user can then open it offline after unlocking.
  A failed sync can retry the same vault. After a reload, the user can
  unlock the hub to open a granted vault.

### Recovery

Choose the cloud or folder that holds the backup. Use the same site hints
as in [first run](#first-run) to recognize a keyring before unlocking it.
Verify access with a synced passkey, recovery words, or approval from
a connected device. Discovery keeps the receiver at 04. A signed grant
for this installation unlocks the explicit offline save in 05.
[Keyring recovery architecture](../../../nook-platform/.cortex/docs/architecture/keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)

### New keyring

On desktop the new-keyring flow opens above the workspace or locked
screen. On phones it replaces the current page. Adopting the keyring
ends the current session midway. After **Name** and
**Key**, “*keyring* is ready” offers to name a first vault or choose Later. Key is one centred column like the
Passkey step: a short title, one line that each keyring has its own
passkey, the diagram Your passkey → *keyring* → Your vaults, and Create
new passkey.

The receiving device opens its own enrollment form. Cancelling returns
to its passkey choices.

## Vault page

- On desktop, the page band shows the vault's name with Import and the browser extension
  control. The extension fills passwords from vaults, so it lives here:
  **Install extension** when it is missing, **Use with extension** when it
  is installed but this vault is not connected (it serves several vaults),
  and an **Extension** tag once it is. There is no keyring button on the
  vault page.
- When another device asks to join the keyring, a banner above the list
  names it with Approve, a link to Devices, and a refresh.
- A search field, type chips, the item count and Add sit above the list.
  Follow the [adaptive UI rules](../../../../.cortex/teams/web-dev/dynamic-skills/ui-design-skills.md#adaptive-layout)
  within the space left for the vault.
  - In compact layouts, selecting an item replaces the list with its
    details. Move focus into the detail view. **Back** restores the search,
    filters and list position. Return focus to the originating row when
    available.
  - At medium widths, let the toolbar reflow. Keep the compact interaction
    until both panes fit. In expanded layouts, show the list on the left
    and the selected item's details on the right.
  - Resizing keeps the same selection, edit draft and focus. Changing the
    layout never reveals a secret. Selecting another item seals the previous
    one again.
- The detail sheet shows each field as a slot. Secret slots stay sealed
  (hatched, masked) until Reveal; revealed passwords and API keys show a
  strength estimate computed by nook-core from length and character mix.

## Keyring management

- The desktop rail links to the [keyring hub](#keyrings-hub), then
  **Overview**, **Vaults**, **Sync**, **Devices**, **Keys** and
  **Settings** in that order. On phones use the
  [four tabs](#phone-workspace) for these destinations.
- Sync shows a dot while the keyring is kept only here. Devices shows the
  pending join count or a dot when a second device is the next step.
- **Overview** reads the keyring as one system. A header carries the
  keyring (monogram, name, fingerprint) and its protection ladder, *Only in
  this browser → Copy kept → On several devices*, from nook-core's keyring
  health, with the single next step. Below it, three linked tiles in the
  order things flow: Vaults (what it holds) *copied to* Sync (where it is
  copied) *opens on* Devices (where it opens), each with a count, a short list
  and its main action; Add a device waits for a cloud provider. A quiet
  security strip links Keys.
  - An unlocked member can inspect the keyring’s creation details,
    including the founding installation and its platform when available.
- **Vaults** creates, renames, and switches the keyring's vaults.
- **Sync** mounts providers on the keyring. The provider list shows each
  provider once; mounts recorded on the keyring but not connected here are
  a warning. Adding a provider shows no description: the page title names
  the task, and the sign-in step draws This device → the provider ← Your
  other devices above its sign-in button, with one line that the sign-in
  stays in this browser. Connect & sync does not draw it again.
  - S3-compatible storage is one step, **Connect & sync**. It lists no
    keyrings and syncs the keyring in use.
- **Devices** lists the keyring's apps (rename, revoke), approves or denies
  join requests, syncs the keyring log, and creates invites (Add an app,
  with the same diagram as the join screen, this device filled in).
- **Keys** says what unlocks the keyring, one fact per key: how many keys
  and whether that is enough (Add a device when there is only one), then each key with the app it unlocks, where it is kept and
  when it was last used; identifiers sit behind Details. Rename stays for
  this browser's passkey.
- Devices and Sync act on the keyring. They need the keyring's app key
  unlocked, not an open vault.
- A keyring with no vault is managed the same way. Unlocked, its card's
  Keyring row opens its overview; Sync, Devices, Add a device, Keys, and
  Settings open in place of the hub with no vault open, and Back returns to
  the overview. Vaults offers New vault on the card. A provider added there
  is saved and receives the keyring's log; the provider's keyring list
  treats the keyring as the one in use, as it does with a vault open.
  Looking at these pages never creates the keyring's log: connecting a
  provider or inviting a device does. Once a provider is added, setup ends
  on the hub with one line that the keyring is set up and synced; a vault
  the keyring holds that this browser does not opens its panel there.
- A vault of the unlocked keyring that this browser does not hold opens
  from its panel: **Open** brings it from the keyring's sync provider with
  the key the keyring granted this browser. The hub shows no separate
  "joined" banner.
- Every vault belongs to exactly one keyring. Cards list a vault under the
  keyring with a verified access record for it (the current keyring first
  when several claim it), and local vaults no keyring has opened yet under
  the current keyring.
  - Selecting a vault on the unlocked keyring card opens its panel.
    The panel shows when and where the vault was registered and which
    app registered it, when known.
- Back on a management page returns to the page management was entered from
  (the vault or the hub).
- Locking from the header keeps the current route so unlocking resumes it.

## Shell

- The keyrings hero (live ciphertext, caret, decrypting title) appears only
  on the hub. Every unlocked page shares one framed sheet; nothing inside it
  is a separate card.
- The right column stacks a page band (title, session tag, page actions), the
  scrolling page, and the status line, divided by hairlines.

## Visual language

- **Unlock** and primary setup buttons, including **Create my vault**,
  use 4px corners and bold labels (700 weight,
  1.0625rem or about 17px). Use 22px icons with a stroke width of 2.5.
  For **Sync with my cloud**, use a 16px label at weight 650, a 23px cloud
  and an 18px chevron. Both icons use a stroke width of 1.8.
  Use the theme’s neutral foreground for the fill and its background for
  text and icons. Keep every state flat, without shadows or edge stripes.
  Use distinct solid fills for hover and press. For `:focus-visible`,
  underline the label with a 3px line offset by 4px. Only forced colors
  mode uses a 2px solid `Highlight` outline.
- Other standard buttons use a 6px corner radius.
  Compact buttons use 4px. Preserve the shapes of switches, icon buttons
  and joined controls.
- Shapes carry roles: key-tag frames for keyring cards, tab frames for the
  hero and the access gate's page bar, sheet frames for setup panels, dialogs,
  and the secret detail, nick frames for slots; lists and bands stay square.
  Filters and method choices are monospace chips; the vault's type filter is
  one outlined track.
- Status uses monospace tags with a dot or icon, never coloured pills.
- The separate new-keyring flow keeps its step bar and labelled Back link.
- Live ciphertext is decorative, `aria-hidden`, and stops for reduced motion
  and hidden tabs.

## Related records

- [devices-and-access.md](devices-and-access.md)
- [password-manager.md](password-manager.md)
- [browser-extension.md](../../../nook-web/nook-web-extension/.cortex/docs/spec/browser-extension.md)
