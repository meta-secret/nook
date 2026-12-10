# Browser Extension Product Spec

## Overview

Status: Implemented direction for #234, #235, #237, #239, #244, #441, and #461.

`nook-web-extension` is the browser integration for Simple Vault. It does not
duplicate the vault application UI. Clicking the toolbar icon opens the
extension's side panel, on first run and on every later launch. Device setup
and unlock happen in that panel. The Unlock of a locked Pilot widget opens it
too. The extension-owned authentication tab remains for pairing, in the
initiating normal window.
Both surfaces use the same device-protection component. A launcher reuses only
a tab whose intent matches the requested action. It leaves an open tab with
another intent untouched and opens the requested intent in a separate tab in
that window. When the user connects an identity, the extension sends its
public keys directly to the configured Simple Vault deployment.
That deployment owns vault creation, import management, unlock, browsing,
editing, recovery, and administration. Its import panels launch the
extension’s direct imports for [Bitwarden Cloud](#direct-bitwarden-cloud-import)
and [Proton Pass](#direct-proton-pass-import).

The extension owns browser-only responsibilities:

- detecting login opportunities;
- rendering a small contextual Nook widget on sites;
- requesting domain matches from its background/WASM runtime;
- filling a credential after explicit user action;
- detecting one-time-code fields and filling a Rust-derived TOTP only after the
  user chooses a saved authenticator;
- offering to save or update a credential in the unlocked extension vault
  session after an explicit Save approval (Simple Vault remains the full
  management surface);
- maintaining separately revocable extension device state and an encrypted,
  extension-owned event-log projection for independent fill.
- offering to create and use website passkeys through an explicit consent
  prompt while preserving browser/security-key fallback.

These responsibilities form two user-facing components: the selected virtual
identity acting through the extension's protected local device key and its
authorized relationship with a website/origin, then password and
website-passkey integration backed by an authorized Simple Vault. The first
belongs to identity management. The second operates on vault-owned content.
Pairing or trusting a site does not create a vault, and a provider credential
does not authorize decryption. See
[identity-vault-architecture.md](../../../../../nook-platform/.cortex/docs/architecture/identity-vault-architecture.md).

The extension is a Simple Vault capability. It must never pair with, receive a
grant from, inject a content script into, or open Sentinel Vault. Rust/WASM
application capability checks enforce the vault-type boundary.

## Product Boundary

- **`simple.nokey.sh`**
  - **Responsibility:** Complete vault UI, unlock, consent, device management, recovery, and settings
- **`simple.meta-secret.io`**
  - **Responsibility:** The same Simple vault UI for organizations that block
    `.sh` domains. It is a separate browser origin. Only the meta-secret
    extension package pairs with it and receives its consent; every other
    build treats it as a Nook vault app host.
- **Extension side panel**
  - **Responsibility:** The panel the toolbar icon opens, docked at full height
    beside the page. It stays open across tab switches in its window. Each
    state has at most one primary action, such as Use my passkey, Unlock,
    Connect an identity, or the Fill of a single listed login. PIN and passkey
    setup and unlock run in place. The connect card stays in place too: it
    follows the one Nook tab where the identity is connected. The panel
    also offers Open vault, Lock, and Connect another identity. It groups This
    site's items by connected identity and vault. Its gates and connect card
    are the companion's keytag cards: a cut corner, monospace labels, and a
    square action bar.
- **Authentication tab**
  - **Responsibility:** Open or focus the shared extension-owned authentication
    tab for pairing, including Connect vault from a Pilot widget.
    It creates or unlocks the extension device with the device-protection
    component it shares with the side panel, then starts pairing.
- **Extension background/WASM runtime**
  - **Responsibility:** Local device key, selected identity, encrypted state, sync, domain matching, and fill authorization
- **In-page auth gate**
  - **Responsibility:** Universal Sign in with Nook gate plus optional unlock/select/fill/save actions
- **Content script**
  - **Responsibility:** DOM detection and the minimum selected fill payload; never vault search, crypto, or provider credentials

The in-page gate never guesses an authenticator item from the current origin.
It opens an extension-controlled picker for every OTP fill.
That picker searches all authenticator items through Rust/WASM.
It shows issuer/account labels only inside the extension document.
It returns the selected opaque item identity to the origin-bound content script.
An empty result stays in the picker.
Vault metadata is not exposed to the website DOM.
Page QR, setup-key, and backup code enrollment uses explicit Pilot actions
(**Add 2FA from this page** / **Save backup codes**).
It uses local decode/extract, WASM validation, and confirmation before any vault
write.
It is never silent page scraping or background scanning.
**Add 2FA from this page** follows the
[authenticator enrollment eligibility contract](../../../../../nook-platform/nook-core/.cortex/docs/spec/authenticator-items.md#browser-enrollment-capture).
The content script supplies visible QR media with nearby setup instructions,
or, without QR media, setup-key instructions in a dialog title or heading,
to the `nook-companion-core` classifier through `nook-companion-wasm`.
Square media or QR labels alone do not enable the action.
QR decoding and setup-key text reading begin only after the trusted action click.
The extension-origin offscreen document decodes QR pictures with the bundled
ZXing reader from PNG data URLs.
Setup-key text comes from the single nearest setup scope.
Rust/WASM resolves the QR and setup-key candidates.
The preview validates the editable Service and Account through Rust/WASM and
keeps Continue disabled until both are valid.

"No vault UI in the extension" means no second vault-management UI. The side
panel and the shared authentication tab contain the standard device-protection
component because WebAuthn needs an extension-owned document and a user
gesture. The side panel also shows non-secret metadata of the site-bound items
Rust matches to the current site (type, title, account, saved host, identity
and vault), with Fill for a login and Fill code for an authenticator. It is not
a vault browser: it cannot search other sites, reveal a password, code or key,
or create, edit, delete, recover, or administer vault items. A bounded extension-owned
authenticator picker may show searchable non-secret 2FA metadata for one
explicit fill choice. It cannot create, reveal, edit, delete, recover, or
administer vault items.

### Direct Bitwarden Cloud import

Simple Vault always shows the direct import action in its Bitwarden panel.
If the extension is missing, selecting the action offers installation.
With the extension installed, the action opens an extension-owned import tab.
The user chooses a Simple Vault paired with the unlocked identity and the
US or EU Bitwarden Cloud region. The API key link opens Bitwarden’s web
vault for that region. Under **Settings → Security → Keys**, the user selects
**View API key** and reauthenticates with Bitwarden. Back in the extension,
the user enters the personal API client ID, client secret, and master
password, then explicitly confirms the import. A session change clears the
form and requires a fresh import.

Before sending an extension message, the tab uses Rust/WASM to seal the
credentials, region, and destination grant to the approved device's public
key. The service worker accepts the sealed request only from the top-level
import tab. The offscreen runtime checks the active recipient and grant,
opens the request, and exchanges the personal API key for an access token.
It uses the token to fetch the encrypted vault, matches the returned profile
ID to the personal client ID, and validates the profile email. It sends that
email to the same region’s prelogin endpoint for key derivation settings.
Rust/WASM uses the master password locally to unlock the source vault.

The offscreen runtime rechecks the grant before decrypting supported V1
personal logins and committing them to the destination. The
[provider integration](../../../../../.cortex/docs/architecture/packages.md#external-provider-integrations-nook-integrations)
runs in Rust/WASM. Simple Vault receives encrypted events through the pairing
bridge. The tab reports counts for imported and skipped records. Unsupported
encryption or unlock settings stop the import and direct the user to the
Bitwarden JSON file option in Simple Vault.

### Direct Proton Pass import

In Proton Pass, the user [creates a regular access token](https://proton.me/support/pass-access-tokens)
with Viewer access to the source vaults they want to import. The import
covers all vaults granted directly to the token. Group and individual item
shares are unsupported. In Simple Vault, the user opens the Proton Pass
import tab in the extension, chooses a paired destination under the unlocked
identity, enters the `pst_…::…` token, and confirms.

The tab seals the token and destination grant to the approved device before
extension messaging. The offscreen Rust/WASM runtime checks the grant and
uses only the authentication portion of the token to open a session with
Proton. It keeps the key material local, authenticates and decrypts the
records in memory, and checks the grant again before committing. A lock,
identity change, or revoked grant stops a pending import. Nook never stores
the token or an intermediate export. The tab receives only result counts or
a failure status. Simple Vault receives encrypted events through the pairing
bridge.

## First Run And Approval

1. The user clicks the extension toolbar button. The side panel opens on the
   standard device-protection ceremony, "Connect your passkey", in place.
2. One user action creates or recovers the separate extension device and
   protects its private key using WebAuthn PRF through Rust/WASM. Existing
   protected devices ask only for their passkey or PIN unlock.
3. When the person unlocks or sets up the extension in the side panel with
   no identity connected, the panel starts the connect itself, once. Otherwise
   the user starts it with Connect an identity, Connect another identity, or
   Connect / pair in the authentication tab. The extension
   then opens the configured Simple Vault `/extension-connect` route. The
   route receives the extension's runtime id and public device request. It
   opens in one Nook tab of the
   requesting window, under the [connect tab](#connect-tab) rule. The side
   panel opens that route directly, never the authentication tab.
   - The route carries no start choice. The page owns create, join, and the
     identity choice.
   - A browser with no keyring shows its first-run screen. There the person
     creates the identity or joins with Add this device. Creating it runs
     the website's normal first run with the website's own passkey: the sync
     provider's identities, or a new identity named here. The consent then
     approves the extension, which selects that identity's first vault.
   - A browser that already holds a keyring shows its card with the request
     beside it. Its one action unlocks the keyring; no vault opens. The
     consent follows in place, whether or not the keyring has a vault yet.
   - The page reports its [connect steps](#connect-steps) to the side panel.

   There is no website-first enable screen, floating companion window, or
   toolbar popup.

4. The user unlocks the keyring on the website with the website's own app key
   and passkey, or creates one. No vault has to be open, or exist. The
   website never asks the extension for its key, and the extension never
   sends it.
5. Simple Vault shows explicit consent. Approving adds the extension to the
   keyring as an app with its own key, through the Rust/WASM authorization
   boundary (`add_identity_member`): each vault's DEK is encrypted to that
   key. Only the Simple app adds the extension; Sentinel never connects to it.
   There is no vault-level approval.
6. Simple Vault sends the keyring approval: the keyring's control log, the
   records of every keyring vault this browser holds (none for a keyring with
   no vault yet), and the keyring's providers sealed to the extension. The
   extension validates and imports them through Rust/WASM into
   extension-origin IndexedDB. It joins the keyring first, with its unlocked
   key; an extension that cannot join (locked, say) stores nothing, and the
   website shows the approval as not taken.
7. The extension is connected to the keyring once it joined: it records the
   keyring (`nook:extension-keyring:<identity id>`) with its app key there
   and the approved access, and lists it in the side panel even with no
   vault. Each vault it pairs carries a current, non-revoked approval and key
   envelope for its protected device. A member extension's Connect starts
   another keyring with its own new key; it never re-approves the keyring it
   already belongs to.

The website origin is a transport and UI boundary, not cryptographic authority
by itself. An unlocked, authorized vault device creates the approval event.

### Live connect tab

Accepted requirement: one connect runs in one Nook tab. The service worker
opens or reuses that tab and returns its id. The side panel then follows the
page's steps over a runtime port. Steps are UI progress only. The grant and
event-log import keep their Rust/WASM validation.

#### Connect tab

The begin-pairing request carries the public device request, the requester's
own `windowId`, and a `connectId`. The window value selects a window and grants
no authority, as on the [active-tab target](#active-tab-target) route.

- The requester creates `connectId` with `crypto.randomUUID()` for each connect,
  before it sends the request. It names the connect page's port; see
  [connect port admission](#connect-port-admission). It only matches that port
  and grants no authority.
- The service worker adds it to the connect URL as `connect_id`. The connect
  URL carries no nonce.
- The authentication tab sends its own random id. No panel follows that connect,
  so the id matches nothing.

1. The service worker reads the selected window itself. The window must exist,
   be a normal window, and match the extension's incognito context.
   - Otherwise the request fails, and the requester shows its start failure.
     A companion popup window left by an older version is not a normal window,
     so a connect from it fails visibly.
2. It queries that window's tabs. A candidate is a tab with an id whose URL
   Rust/WASM classifies as the runtime Simple Vault origin. A tab without an
   id or a readable URL is no candidate.
3. When candidates exist, it reuses one:
   - the window's active tab, when it is a candidate;
   - otherwise the first candidate in tab-strip order, the lowest tab index.
4. It navigates the reused tab to the fresh connect URL and makes it active.
   - Without a candidate, it opens the connect URL in a new active tab of that
     window.
5. It focuses the window and returns the tab id.
   - A failed browser call rejects the request, and the requester shows its
     start failure.

The side panel follows the returned tab. The authentication tab ignores the id
and closes, as before. Nothing else opens a page during the connect.

- **Prohibited:** open another connect tab while a Simple Vault tab is open in
  the panel's window, or reuse a Simple Vault tab of another window.
- **Required:** navigate the panel window's active Simple Vault tab to the new
  connect URL and return its id to the panel.

#### Connect steps

On the connect route with a valid request, the page opens one long-lived port
to the extension id named in its URL. It uses `chrome.runtime.connect` over the
existing `externally_connectable` channel, with the URL's `connect_id` as the
port name. Leaving the route closes the port.

- A connect URL without `connect_id` still connects. The page opens no port,
  because no panel could tell that port apart.

- **`opened`:** the page loaded and opened the port.
- **`unlock`:** the browser holds a vault. The person unlocks it and chooses
  the identity to connect.
- **`choosing`:** the browser holds no vault. The person creates a first vault
  or joins.
- **`creating`:** an actual creation is under way. That is a first-vault setup
  in its Protect or Backup stage, a creation waiting for this device, or the
  new-identity flow.
  - Starting the app is not creating. While the app initializes with no
    creation under way, the page reports nothing after `opened`.
  - A join in progress stays on `choosing`.
- **`consent`:** the page shows the extension consent, through authorization,
  grant preparation, and delivery.
- **`approved`:** the extension accepted the grant and event log.
- **`failed`:** the page could not finish, with `reason`:
  - `authorization`: the vault did not authorize the extension device;
  - `grant`: the page could not prepare or confirm the grant;
  - `delivery`: the extension did not take the grant.

The protocol rules:

- `ExtensionConnectSteps` decodes each message strictly. An unknown kind,
  reason, or field is a protocol failure.
- A step carries no identity data and grants nothing.
- The page sends `approved` only after the grant and event-log
  `onMessageExternal` delivery returned success. The panel's re-read therefore
  sees the imported identity.
- The page skips a step equal to the one it just sent: the same kind, and for
  `failed` the same reason. The panel shows the latest step.
- The page opens one port per page. It never reconnects, retries, or polls
  after a disconnect.
- With no panel listening, the port closes. The page's own create, join, and
  consent flow is unaffected.

- **Prohibited:** send `approved` once the vault approved the device but before
  the extension took the grant, or add the identity's label to a step.
- **Required:** derive `approved` from the consent workflow's delivered
  outcome alone. Keep every step free of identity data.

#### Connect port admission

Chrome hands an external `runtime.connect` to every listening extension
document. Each open side panel, one per window, therefore sees each page's port.

- The side panel document listens on `chrome.runtime.onConnectExternal` only
  while its connect is pending. The service worker registers no
  `onConnectExternal` listener.
- The panel knows its `connectId` before the connect tab opens. A port can
  therefore be matched whenever it arrives, before or after the tab id.
- A panel admits a port only when every condition holds:
  - the port name equals the pending connect's `connectId`;
  - `sender.tab` exists, with a `windowId` equal to the panel's window;
  - `ExternalSenderTrustPolicy`, the Simple Vault origin rule of external
    messages, admits the sender;
  - no port is admitted yet for this connect.
- A port with another name is disconnected at once, without the sender check.
- The sender check has two failure results:
  - A `false` result rejects only that port.
  - An evaluation that errors ends the connect. For example, the companion
    WASM failed to load in the panel. The card returns with the localized
    sender-check failure.
- A port that closes during its sender check is not admitted. A reloaded page
  connects again under the same name.
- The panel reads steps as they arrive. The connect card applies them once it
  knows the tab id, so the arriving tab id re-reports the admitted page's
  latest step.
- Once the tab id is known, `chrome.tabs.onRemoved` for that tab ends the
  connect, also before its page connected. The card returns.
- The panel disconnects every other port at once.
- An undecodable message on the admitted port disconnects it. The card returns
  with an alert.
- A disconnect of the admitted port ends the connect, and so does closing the
  connect tab. The card returns, and nothing reconnects.
- After `approved`, the panel closes the port.
- A status change that moves the panel to another view also closes the port,
  for example Use this identity or a lock. The
  [Toolbar Behavior](#toolbar-behavior) connecting state describes the result.

- **Prohibited:** a panel follows the first trusted port that arrives, from
  another Simple Vault tab of its window or from a page in another window.
- **Required:** the panel follows only the port named with its own
  `connectId`. It rejects that name from another window, because
  `sender.tab.windowId` names that window.

### Current Primary Device-Key And Authentication UX

The Simple Vault website and the extension are two separate apps. Each app
has its own app key, protected by its own passkey or PIN. The website only
ever uses its own app key. It never requests, adopts, or holds the
extension's app key, and the extension never seals its key for the website.

This rule applies to both supported starting points:

- **Extension first:** opening `/extension-connect` on a browser with no
  keyring runs the website's normal first run with the website's own passkey.
  The consent then approves the extension.
- **Existing website vault:** the website, unlocked with its own passkey,
  approves the extension as another app of the identity. Rust adds a
  vault-key envelope for the extension public key.

Each app unlocks and locks on its own. Refreshing the page, locking and
reopening the vault, or opening Simple Vault from the extension asks for the
website's own passkey or PIN, never for the extension.

The extension and website are different WebAuthn relying-party origins. They
cannot share one passkey credential, so each app has its own passkey
ceremony. Deleting the extension leaves the website's app key and its vaults
intact.

## Toolbar Behavior

- The toolbar icon opens the extension's side panel, `side-panel/index.html`,
  which is the manifest's `side_panel.default_path`. At startup the service
  worker calls `chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true })`.
  - The manifest has no `action.default_popup`, so the side panel is the only
    toolbar surface.
  - A rejected `setPanelBehavior` call stays observable as a constant warning.
    No popup replaces the panel.
- The panel docks at full height beside the page and stays open while the user
  switches tabs in its window. Opening Simple Vault, the authentication tab, or
  any other page never closes it.
- The header carries the Nook mark, the Browser companion label, a state chip,
  Open vault as a secondary link, and Lock while the device is unlocked.
- Each panel state has at most one primary action:
  - **Not set up:** the shared device-protection ceremony runs in place under
    the title "Connect your passkey". Its primary action, "Use my passkey",
    authenticates with an existing passkey. The explicit "No passkey yet?
    Create one" action creates a new passkey instead. A cancelled prompt never
    establishes credential absence. When passkeys cannot protect this browser,
    the ceremony offers PIN setup.
  - **PIN locked:** a PIN field and Unlock.
  - **Passkey locked:** Unlock with passkey, run in place.
  - **Unlocked with a paired vault:** This site leads, with one section for
    each connected identity and vault. The identity sync status and Connect
    another identity follow those sections. Connect another identity starts
    a connect at once and shows the connect card in place while it runs. This
    site has no separate list of identities; All connections lists them.
    The footer offers All connections only on This site, and only while the
    unlocked panel has paired vaults.
  - **All connections:** a page of the panel, with Back to This site. Each
    connected identity is a keytag card listing its vaults: what each vault
    does, the default one marked, and Make default on the others. The
    unlocked identity is tagged Unlocked; another identity is tagged Locked
    and offers Use this identity, which locks this one and shows that
    identity's own unlock in place. The footer leaves while it shows, and a
    lock or a vault list that is no longer paired returns to This site.
  - **Unlocked with no paired vault:** the connect card leads with one action,
    Connect an identity. Right after an unlock or setup in the panel,
    connecting is the only next step, so the panel starts it at once, once;
    after the tab closes or the connect fails, the card offers Connect an
    identity.
  - **Next identity's key:** when Rust stages a new identity, its passkey or
    PIN setup runs in place with Cancel. The ceremony replaces the page
    content; the footer keeps its own rule. Status re-reads leave that
    ceremony in place until it ends.
    - Cancel ends the connect. The panel then shows its current page.
    - While no identity is connected, that page is the connect card.
    - With paired vaults, it is This site with Connect another identity. It
      is All connections when the footer opened that page during the
      ceremony.
  - **Connecting in the Nook tab:** the service worker opened or reused the
    [connect tab](#connect-tab), and the card follows its
    [steps](#connect-steps).
    - A live status line shows the page's current step.
    - The tab opens or is reused in front, and the card then has no action.
      Show Nook tab appears only after another tab of the panel's window
      becomes active; it brings the Nook tab back to the front and leaves.
    - "Continue in the Nook tab." shows only while the panel waits for the
      page's first step.
    - A `failed` step shows the page's failure line. The person retries in the
      tab.
    - `approved` ends the connect. The panel reads its vaults again, so the
      new identity appears at once.
    - A closed, reloaded, or navigated tab returns the card.
    - Each of these returns the card with an alert:
      - a protocol failure;
      - a sender check that could not be evaluated;
      - a tab that could not open.
    - Closing the panel ends the connect.
    - Use this identity on All connections ends the connect too. It locks
      this identity, and the status change that moves the panel to another
      view stops a running connect: the panel closes the page's port, and the
      connect state resets. A lock or lease expiry elsewhere does the same.
      - The Nook tab stays open, and its page flow is unaffected. A grant that
        page delivers later shows on the panel's next vault read.
  - **Failure:** a device-status error or an initialization failure shows a
    failure view, never the setup ceremony. A paired-vault load failure shows
    its own failure view rather than the no-vault state.
- Neither connecting an identity nor All connections opens the
  authentication tab.
- The panel follows device state that changes elsewhere, such as an unlock in
  the authentication tab or a lease expiry. It re-queries status
  on focus, visibility, and tab events rather than listening for runtime
  broadcasts.
- This site names the active tab's display host. It lists the site-bound items
  (logins, authenticators, passkeys and API keys) Rust matches to that site,
  filtered by what the page needs. Each row shows a type icon and label, title,
  and account with saved host. Logins offer an explicit Fill, authenticators
  Fill code; passkeys and API keys are view-only.
  - It follows tab activation and URL changes in the panel's window. It also
    lists again when a site page starts or stops showing an authenticator
    setup, which the worker announces on the vault revision channel.
  - It shows one section for each paired identity and vault that a
    password-filling grant covers. The header names both, as in
    "Personal · test". Rust supplies "Other vaults" for a missing identity
    name and "Unnamed vault" for a missing vault name.
  - A row does not repeat its vault name.
  - A section with no matching row shows "Nothing for this site".
  - A section of an identity other than the unlocked one carries the
    other-identity tag ("Locked" in English).
  - When no section lists a row, Rust's copy for the page's need names the site
    above the sections.
  - One listed row, counted across all sections, gets the primary action.
    Several rows each get a secondary action.
  - A tab without a website shows "No website in this tab". A Nook vault app
    shows "Nook can't fill on this page". Neither shows a Fill button.
  - Those pages, and a page no connected vault fills, still list each
    connected identity and vault as an "identity · vault" header, so an
    identity connected a moment ago shows at once. The panel re-reads its
    vaults when the connect page reports `approved`, so no refresh is needed.
  - The [side-panel This site and Fill route](#side-panel-this-site-and-fill-route)
    requirement governs the listing and Fill.
- Pairing uses the extension-owned authentication tab per initiating normal
  window. The service worker focuses an existing tab only when its intent
  matches the requested action. It leaves a different-intent auth tab untouched and opens the
  requested intent in another tab in the source window. It does not focus an
  auth tab in another normal window.
- Existing companion popup windows created by older versions are not closed or
  focused automatically, preserving any in-progress passkey ceremony; the next
  launch opens or focuses the authentication tab in the current normal window.
- Before approval, the authentication tab shows device setup or device
  unlock. Completing that action lands on a companion home that explains the
  protected browser identity, its vault connection, and the actions available
  next.
- After a grant and usable encrypted event-log projection are persisted, unlock
  or a ready session shows the same companion home. Closing and reopening the
  tab during the live session lease leaves the companion ready for site
  authentication. Grant metadata by itself never produces connected state, and
  a connected unlock never auto-opens Simple Vault.
- The extension serves several vaults at once: it keeps one grant per paired
  vault and fills passwords and passkeys from all of them. The companion home
  lists every paired vault, grouped under the identity it belongs to (vaults
  paired before identities were recorded sit under "Other vaults"). Each row
  shows the vault's item count, from the unlocked Rust/WASM projection, and
  what the grant allows (passwords, passkeys); unavailable counts stay hidden
  rather than guessed.
- One paired vault is the default: new logins are saved there and it leads
  every list. Make default on another row rewrites only the setup record
  (`select_default_vault` in the companion core); grants are untouched.
- Connect another identity starts pairing (it is the primary action while no
  vault is paired, or when the tab was opened to pair); Open Nook opens the
  web app. When the unlocked key already belongs to a replicated identity, the
  next identity first gets its own key (see Identity membership).
- A group whose key is not the unlocked one offers Use this identity: the
  extension selects that identity and asks for its own unlock.
- The tab starts the Simple Vault approval route only after an explicit
  Connect / pair action (or Open Simple Vault).
- The Simple Vault header vault menu lists every local vault in the viewport.
- The vault that currently holds the companion grant shows a connected badge.
- An unlocked vault that is not the connected vault can start pairing from that
  menu.
- The companion tab can start pairing another vault while a grant already
  exists.
- Never put vault item browsing or editing in the launcher or the side
  panel. Connection settings (the default vault, which identity is
  unlocked) are not vault management and may appear in both.
- Management actions originating from the widget open the corresponding Simple
  Vault route rather than recreating that interface in the extension.
- Authentication-tab controls use the same neutral primary tokens as nook-web dark
  mode rather than a separate green button style.

The Simple Vault base URL is build-selected rather than hard-coded. One builder
input, `NOOK_EXTENSION_VAULT` (`task extension:build VAULT=<name|url>`), names
it: a companion WASM target name or an absolute Simple Vault URL. An absent or
empty input selects `nokey`, and an unknown name fails the build. Each build
pairs with exactly one Simple Vault:

- production (`nokey`, the default): `https://simple.nokey.sh/`;
- production for organizations that block `.sh` (`meta-secret`):
  `https://simple.meta-secret.io/`, which shares `https://sentinel.nokey.sh/`;
- development: `https://simple.dev.nokey.sh/`;
- PR preview: `https://pr-<number>.nokey-simple.pages.dev/`;
- local (`localhost`): `https://localhost:5173/`, served with the
  repository's locally trusted development certificate.

The production, development, local, and each per-PR build have distinct,
deterministic extension ids. The `meta-secret` production package has its own id,
the name "Nook Passwords (meta-secret.io)", and its own extension storage, so it
installs beside the `nokey` package, which keeps the production id. Rust's known
Simple vault list decides which targets get their own identity: only
`meta-secret`. The `nokey`, `localhost`, and URL targets keep the channel
identity.
Rebuilding one channel preserves its extension-origin IndexedDB and passkey RP
identity.
Switching channels cannot reuse extension-private state.
The sealed image publishes the tested bundle as a root-level ZIP plus
`extension.json` metadata and a SHA-256 checksum under the matching site
deployment's `/downloads/` path. The meta-secret package is a manual ZIP on every
channel. It ships inside the Simple vault artifact under `/downloads/` as
`extension-meta-secret.json`, `nook-passwords-meta-secret-<version>.zip`, and its
`.sha256`, so `https://simple.meta-secret.io/downloads/` serves it. The Simple
vault offers the package for its own host through Rust: on
`simple.meta-secret.io` it reads `./downloads/extension-meta-secret.json`, and
elsewhere `extension.json`. It never offers the `nokey` package on the
meta-secret host. The vault discovers the installed extension's runtime id from
the bridge script, which only the extension built for that origin injects. A
production release attaches both packages' files to the GitHub Release.
PR and development bundles are unsigned developer artifacts.
They must be unzipped and loaded through the browser's extension developer mode.
The supported developer launcher resolves hosted builds from that metadata.
It binds the archive and checksum URLs to the selected deployment origin.
It verifies SHA-256 before extraction.
It activates a release atomically through a stable channel-specific path.
It uses an isolated Nook browser profile.
Brave, Chromium, and Chrome for Testing receive the verified directory through
`--load-extension`.
Branded Google Chrome removed that switch in Chrome 137.
The launcher opens its extension manager instead.
It requires a one-time **Load unpacked** selection of the verified `current`
directory.
Development, production, and every PR number have separate install and profile
directories.
The launcher never modifies or silently installs into the user's normal browser
profile.
Failed downloads, metadata checks, checksum checks, or archive validation leave
the prior active release unchanged.

Interactive local development uses HTTPS so passkeys, CloudKit, OAuth, and
extension-to-site messaging run under production-like secure-context rules.
The extension page itself remains a `chrome-extension://` origin. Its WebAuthn
option builders omit `rp.id` / `rpId` so Chromium selects the isolated
extension RP ID; the Simple Vault website supplies `localhost` explicitly.
Internal Playwright tests may continue to use loopback HTTP when real browser
identity and provider ceremonies are stubbed.

The manifest and runtime authorization bind each deployed extension to the
matching isolated Simple origin. Sentinel origins cannot message or approve the
extension. Autofill and website-WebAuthn content scripts exclude every Simple
and Sentinel Nook host (production, development, and PR previews) and the
production Simple origin `simple.meta-secret.io`, not only the build's
configured Simple origin, so a mismatched channel never shows the in-page auth
gate on vault apps. The Simple Vault bridge content script and
`externally_connectable` remain bound to the configured Simple origin only, so
a build never pairs with a second Simple origin.

### Side-panel This site and Fill route

Accepted requirement: the extension side panel lists the active tab's
site-bound items under This site and fills a login or an authenticator code
only after an explicit Fill or Fill code. The panel sends only an opaque item
identity and a window selector. The service worker derives the tab and origin
itself. Rust classifies the page, matches and filters the items, and
re-matches the item before a fill. The top-frame content script obtains the
login or code through the existing sender-bound path and fills it. A fill never
submits, and no plaintext reaches the panel.

#### Panel sender and payload

- The service worker admits a This site or Fill request only from the
  side-panel document. That sender carries this extension's id and the exact
  side-panel page URL and, like any document, a `documentId`, but no `tab`
  or `frameId`.
- Every other sender receives `forbidden`:
  - content scripts and the login-picker frame;
  - the authentication tab and the offscreen document;
  - other extensions and side-panel path variants;
  - the side-panel page opened in a normal tab.
- A listing request carries only `windowId`. A Fill or Fill code request
  carries only `windowId` and the opaque `itemId` (`vaultStoreId`, `secretId`).
  - Strict decoding rejects unknown fields and bounds every string.
  - An undecodable request receives `forbidden`.
  - No request carries an origin, URL, host, tab id, frame id, or username.
- The side-panel page is not web-accessible. The manifest adds only the
  `sidePanel` permission.

- **Prohibited:** accept a panel-supplied origin or tab id, or admit the panel
  through a check that any same-extension page passes.
- **Required:** admit only the side-panel sender shape with a strictly decoded
  payload. Answer every other sender or payload with `forbidden`.

#### Active-tab target

Chrome does not identify a side panel's window to the service worker, so the
panel supplies `windowId` from its own window. That value selects a window and
grants no authority. Both routes resolve the target the same way, and Fill
resolves it again at Fill time.

1. The service worker reads the selected window itself. The window must exist,
   be a normal window, and match the extension's incognito context.
   - Otherwise the route returns `page-unavailable`.
2. It queries that window's active tab and requires exactly one tab with an
   integer id.
   - Otherwise the route returns `page-unavailable`.
3. It reads the tab URL itself and passes it unchanged to Rust/WASM.
   TypeScript never parses or classifies the URL, and nothing stores or logs
   it.
4. Rust classifies the URL as a website, a non-web page, or a Nook vault app.
   - **Website:** only an `http:` or `https:` URL with a host. Its origin
     follows URL origin semantics.
   - **Display host:** lowercase, without userinfo, port, path, query, or
     fragment. It keeps `www` and punycode, so a lookalike internationalized
     name cannot display as the name of another site.
   - **Non-web page:** `chrome:`, `chrome-extension:`, `about:` including
     `about:blank`, `data:`, `file:`, `view-source:`, `javascript:`, `blob:`,
     `ftp:`, and `wss:` pages. An empty, malformed, or missing URL is non-web
     too. The route returns `non-web`, and the panel says that the tab has no
     website.
   - **Nook vault app:** Simple and Sentinel production, development, and PR
     preview hosts, and the Simple alias `simple.meta-secret.io`, including
     their trailing-dot forms. The route returns `page-unavailable`, and the
     panel says that Nook cannot fill on this page. A lookalike such as
     `simple.nokey.sh.example.com` or `simple.meta-secret.io.example.com`
     stays a website.
   - Neither non-website result calls the vault session or lists logins.
5. If the tab query or the classification fails, the listing returns
   `list-failed` and Fill returns `fill-failed`. Such a failure is never shown
   as a page state.

- **Prohibited:** report a failed tab query as a tab without a website, or
  format the display host from the tab URL in TypeScript.
- **Required:** return `list-failed` or `fill-failed` for that failure. Show
  only the display host that Rust derived from the active tab.

#### This site listing

1. The service worker admits the sender and decodes the payload.
2. It resolves the [active-tab target](#active-tab-target). Only a website
   continues.
3. The authorization generation must be current, with no lock cleanup
   pending.
   - Otherwise the route returns `locked`.
4. A password-filling grant must exist.
   - Otherwise the route returns `unpaired`.
5. A session status probe must report an unlocked session.
   - A locked session returns `locked`.
   - A failed probe returns `list-failed`.
6. The service worker asks frame 0 of the tab once for its page need. The
   content script classifies its forms with Rust when asked, and Rust maps the
   workflow: a one-time-code challenge needs authenticators, a login, sign-up
   or password-change form needs logins, and any other page needs every
   site-bound kind. A page that shows an authenticator setup, including a
   formless setup dialog that Rust matches as enrollment, needs every
   site-bound kind and the setup offer. Nothing caches the need.
   - No content script answering returns `page-unavailable`; an unusable answer
     returns `list-failed`.
7. Each password-filling grant's worker-only `ListSiteSecrets` session request
   returns the Logins, Authenticators, Passkeys and API keys Rust matched to the
   derived origin, as display fields only. Logins follow
   [general login website matching](#general-login-website-matching).
   - A failed or malformed grant answer returns `list-failed`, never an empty
     list.
8. Rust filters every grant's matches by the page need and presents one
   section for each password-filling grant.
   - Identities follow the order of their first grant, with named identities
     before unnamed ones.
   - An identity's vaults stay adjacent, in grant order.
   - Rows follow kind, then title, then account.
   - Rust selects every label, action, section-empty and empty-state key.
9. The service worker checks the generation again after the listing.
   - A stale generation returns `locked`.

The listing obeys these rules:

- The reply holds the Rust display host and Rust's presentation: the sections
  and a summary.
  - A section holds the identity label, the vault label, the vault's store id,
    and either its rows or Rust's section-empty key. A label is a saved name
    or Rust's unnamed-label key.
  - A row holds the type, opaque item id, type label key, title, account,
    saved host, and action. It holds no vault label.
  - The summary is `Listed` when any section lists a row. Otherwise it is
    `Empty`, with Rust's empty state for the page's need.
- The reply carries no password, TOTP seed or code, key, passkey private data,
  saved website URL, tab URL, authorization generation, or device key.
- The panel derives a section's other-identity tag from the section's vault
  store id and the paired-vault groups it already holds. A section is current
  only when the group that holds its vault has the unlocked key.
- The route never opens the authentication tab.
- The panel keeps the listing in component memory. It clears the listing on
  lock or session-state change, on tab activation or URL change in its window,
  and when the panel hides or unloads.
- The panel never reads, logs, or stores the tab URL or origin.
- One listed row, counted across all sections, gets the primary action.
  Several rows each get a secondary action.
- The listing outcomes form a closed set. The panel renders every outcome with
  English and Russian catalog text:
  - **Ready:** `ready` with Rust's sections. Rust's empty state for the page's
    need, naming the site, appears above the sections only when no section
    lists a row.
  - **Request or page:** `forbidden`, `non-web`, and `page-unavailable`.
  - **Session and grants:** `unpaired` and `locked`.
  - **Failure:** `list-failed`.

- **Prohibited:** show "nothing saved" after a grant transport fails, match,
  filter, group or order items in TypeScript, or show an unlocked list after a
  lock cleanup started.
- **Required:** return `list-failed` for that failure and list only Rust's
  sections and rows. Return `locked` while the generation is stale or a cleanup
  is pending.

- **Prohibited:** omit a paired vault's section because it has no matching row,
  or show the page's empty state while another section lists a row.
- **Required:** show a section for every password-filling grant, with
  "Nothing for this site" in an empty one. Show the page's empty state above
  the sections only when no section lists a row.

#### Add 2FA from this page

Rust's listing carries a page offer. For the authenticator setup need it is
**Add 2FA from this page**, with Rust's label key; otherwise it is absent.

1. The panel sends only its window. The service worker admits the panel
   document and resolves the [active-tab target](#active-tab-target).
2. Frame 0 receives a trigger with the derived origin and nothing else. A
   changed origin answers `tab-changed`.
3. The content script starts the enrollment that its Pilot widget offers,
   with the same revalidation and preview. Only that ceremony decodes the QR
   code or reads the setup key, and it writes to the vault only after the
   user confirms in the widget.
4. Without such an offer, the page answers `no-setup`. The panel shows the
   outcome in English and Russian catalog text and never shows a secret.

- **Prohibited:** read the QR payload or setup key for the offer, or send
  either through the panel or the worker.
- **Required:** start the page widget's consented ceremony and report only
  its start or the reason nothing started.

#### Fill

The service worker checks the request first:

1. It admits the sender and decodes the payload, as for the listing.
2. It resolves the [active-tab target](#active-tab-target) again. Nothing
   about the target is reused from the listing.
3. The authorization generation must be current, with no lock cleanup
   pending.
   - Otherwise it returns `locked`.
4. It checks the password-filling grants.
   - With no password-filling grant, it returns `unpaired`.
   - When no grant covers the item's vault, it returns `item-not-found`.
5. A session status probe must report an unlocked session.
   - A locked session returns `locked` without opening the authentication
     tab.
   - A failed probe returns `fill-failed`.
6. It runs a fresh fail-closed listing for the item's vault and the derived
   origin.
   - A failed listing returns `fill-failed`.
   - If the exact item is absent, it returns `item-not-found` and sends
     nothing to the tab.
7. It checks the generation again.
   - A stale generation returns `locked`.
8. It messages only the tab's top frame. The message carries the derived
   origin, the item's opaque identity, and the current generation, and no
   credential.
   - If no content script answers, it returns `page-unavailable`.
   - A content-script reply that it cannot decode returns `fill-failed`.

The top-frame content script then fills:

1. It accepts the trigger only as a runtime message from this extension. A
   page `postMessage`, DOM event, or page-world bridge never triggers a fill,
   and subframes ignore the trigger.
   - An undecodable trigger returns `fill-failed`.
   - If its own origin differs from the derived origin, it returns
     `tab-changed` and requests no reveal.
   - While a Pilot fill is interacting or actuating, it returns `fill-failed`.
2. Rust's fill-saved-login capability must allow the document's workflow. Only
   a Login workflow qualifies, including a username-only step.
   - Otherwise it returns `no-login-form` and requests no reveal. Signup,
     password-change, one-time-code, and manual-checkpoint workflows return
     `no-login-form`.
   - If the workflow cannot be discovered, it returns `fill-failed`.
3. It revalidates the workflow, then reveals through the existing
   sender-bound `nook:website-login-fill` path. Rust re-matches the item
   against the content script's own origin.
   - If that revalidation fails, it returns `no-login-form`.
   - A lock that the reveal observes returns `locked`.
   - Any other reveal failure returns `fill-failed` and leaves the fields
     untouched.
4. It confirms the Fill is still approved and revalidates the workflow again
   before writing.
   - A session change withdraws the Fill, which returns `fill-failed`.
   - An empty revealed username returns `fill-failed`.
   - A Pilot fill that started meanwhile returns `fill-failed`.
   - If revalidation fails after a partial fill, it clears the filled fields
     and returns `fill-failed`.
5. It writes the values only into the revalidated login fields and returns
   `filled`.

The route enforces these limits:

- Fill never submits a form, activates Next or another advance control, or
  starts a continuation. On Google's identifier step it fills the username
  only, unlike the
  [selected Google username advance](#google-two-step-login).
- Plaintext lives only in the content script's locals for that one fill.
  Replies to the service worker and to the panel carry only the outcome.
- The panel never calls `chrome.tabs.sendMessage` or `chrome.scripting`.
  The extension has no `scripting` permission.
- The route writes no browser storage, IndexedDB record, pending request, or
  vault event. A later manual submit follows the existing login-save path.
- The route never retries, reports silent success, or falls back to Pilot or
  the authentication tab.
- Neither route logs on success. An unexpected failure logs at most a constant
  message and its outcome kind, never a username, URL, item identity, or
  listing content.
- The Fill outcomes form a closed set. The panel renders every outcome with
  English and Russian catalog text:
  - **Success:** `filled`.
  - **Request or page:** `forbidden`, `non-web`, `page-unavailable`, and
    `tab-changed`.
  - **Session and grants:** `locked`, `unpaired`, and `item-not-found`.
  - **Form or fill:** `no-login-form` and `fill-failed`.

- **Prohibited:** reuse the listing's origin after the user switched tabs,
  submit the form after Fill, or return the username to the panel.
- **Required:** derive the origin again at Fill and require the item in a fresh
  listing. Return `tab-changed` when the page's origin changed before delivery.
  Fill only the revalidated fields, then reply `filled` alone.

#### Fill code

Fill code runs the Fill gates above with these differences:

- After the session probe, the service worker runs a fresh `ListSiteSecrets`
  for the item's vault and the derived origin. The exact item must be an
  Authenticator there, because the code session request is not bound to a
  site. Otherwise it returns `item-not-found` and sends nothing to the tab.
- The frame-0 trigger carries the derived origin, the item's opaque identity
  and the current generation, and no code.
- The content script requires Rust's fill-TOTP action for the document's
  workflow, or returns `no-code-field`. It revalidates the workflow, obtains
  the code for that same item through the existing sender-bound authenticator
  route, revalidates again, and writes the unexpired code only into the
  Rust-detected one-time-code field. It never submits or advances the form.
- The outcomes add `no-code-field` and otherwise match the Fill outcomes.

#### Session gate and panel isolation

- The offscreen session refuses every request from a content script or any
  other sender outside the extension. Content scripts never reach it directly.
- Only the service worker may send a request that does any of these:
  - reveals a login, or lists or uses authenticators or passkeys;
  - writes, imports, exports, or pairs vault data, or joins or refreshes an
    identity;
  - stages a login save or seals identity material;
  - resets the session, migrates providers, or classifies grant authority.
- The remaining session requests are accepted from the service worker or an
  extension page. They cover device status, setup, recovery, unlock, and lock.
  They also cover identity connection and activation, the vault summary, and
  login listing.
  - The session login listing returns each login's secret id, username, and
    saved website URL and host, never a password. The service worker and
    extension pages may request it.
- The panel registers no `chrome.runtime.onMessage` listener, because runtime
  broadcasts can carry plaintext.
  - Its only runtime listener is `onConnectExternal`, for the connect page's
    port, registered only while a connect is pending. It admits a port only
    under the [connect port admission](#connect-port-admission) rule and reads
    only strictly decoded steps.
- The panel's outgoing messages form a closed set. The set holds the three
  side-panel requests and these others:
  - **Service worker:** lock, open vault, and begin pairing for the
    [connect tab](#connect-tab).
  - **Paired vaults:** the vault query, the identity refresh, and select
    default for Make default.
  - **Session:** the status, setup, and unlock requests of the shared
    device-protection component. It also holds the begin and cancel
    identity-connection requests, and activate identity for Use this identity.
  - The panel sends no companion-launcher request.
  - None of them lists logins, reveals a credential, or returns a vault secret.

- **Prohibited:** the side panel reveals a login through the offscreen session,
  or lists logins there instead of through the service worker.
- **Required:** the offscreen gate refuses the reveal from any extension page.
  The panel's closed message set has no session listing request, so the panel
  lists logins only through the service worker's This site request.

## Nook Pilot Authentication Control Plane

The in-page auth gate is the visible HUD for **Nook Pilot**, an
extension-owned authentication control plane. Nook Pilot follows the reusable
workflow shape `Observe -> Understand -> Propose -> Approve -> Act -> Verify ->
Save`. It reports where the user is in a login, signup, password-change,
passkey, or second-factor ceremony and offers one safe next action plus manual
takeover.

The layers have intentionally different responsibilities:

- content scripts are sensors and actuators: they report bounded, non-secret
  structural observations and perform only the selected DOM action;
- `nook-companion-core` classifies observed fields and login context. Direct
  and offscreen calls use the same companion WASM classifier. The Rust
  workflow chooses the stage, progress, next action, and required approval.
- the extension background/offscreen runtime is the control plane: it binds
  requests to the sender tab/origin and holds the unlocked encrypted session;
- the widget is the cockpit HUD: it renders safe state and consent, never vault
  contents or secret material;
- Simple Vault remains the complete management and recovery surface.

The initial production slice classifies login (including email-first /
username-only steps used by Microsoft, Slack, and similar SSO shells),
signup, password-change, and standalone one-time-code structures through
Rust/WASM.
Username detection uses autocomplete tokens plus identity heuristics
(`loginfmt`, `login_email`, account/email labels).
It still ignores newsletter-style email fields.
One-time-code detection uses autocomplete tokens and identity words plus
Rust-decided second-factor route evidence and code-shaped entry hints
(`inputmode`, `maxlength`, `pattern`); a masked field that Rust classifies as a
one-time code is not counted as a password.
Credential matching follows the [general login website matching](#general-login-website-matching)
policy for every site.
It performs explicit login selection/fill/submit and TOTP selection/fill.
It shows a verification-wait state only after a site form was actually
submitted.
A filled-only login or TOTP remains at the current checkpoint for manual review
and submission.
After a submitted login, Nook Pilot stages credentials in extension memory for
the [submitted-login save opportunity](#submitted-login-save-opportunity).
A submitted sign-up uses the same opportunity and eligibility; see
[capture a submitted sign-up](#capture-a-submitted-sign-up).
Password-change saves retain their Rust-classified outcome requirement.
Their durable writes through the unlocked extension WASM session
(`add_secret` / `replace_secret`) require a Sufficient verdict from
`AuthenticationOutcomeDecision`; navigation alone never counts for that flow.
Content scripts report only bounded non-secret signals
(`data-nook-auth-outcome`, auth-field presence, bounded control labels,
authenticated affordances, SPA mutation, iframe context, elapsed time).
Site-specific plugins may add markers through that adapter attribute.
They must not scrape secrets or bypass the Rust classifier.
Signup and password-change pages may offer **Generate password** through
Rust/WASM.
Generated values fill only `new-password` fields.
They stay in page memory until an evidence-gated Save / Update.
CAPTCHA, terms acceptance, and email-verification style checkpoints force Take
over.
Pilot-guided 2FA enrollment stages an otpauth setup (from a QR or a visible
setup key) in extension memory after consent.
It fills the verification code via Rust/WASM.
It encrypts the authenticator only after Sufficient outcome evidence.
Consented backup-code capture follows.
Secrets never appear in the HUD.

The companion tab “Ready / Connected” state means the extension device is
paired to a vault. It is not login detection. Login detection is the in-page
Nook Pilot HUD; the companion may also show a one-line current-tab hint
(“Login form detected on this page” / “No login form detected”).

### Submitted-login save opportunity

Accepted requirement: a submitted login may produce **Save this login?** after
Rust classifies bounded evidence as eligible. This is an opportunity to save
the submitted credential, not proof that an arbitrary server authenticated it.
`LoginSaveOutcomeDecision` is separate from `AuthenticationOutcomeDecision`.
The existing password-change and 2FA outcome requirements remain unchanged.

- **Prohibited:** label a generic login transition “confirmed login success,”
  or use unrelated signup or 2FA success to offer a login save.
- **Required:** describe an eligible submitted login as **Save this login?**.
  Preserve the separate success and 2FA verdicts for their existing flows.

#### Capture actual login intent

- Rust classifies trusted native form submission, Enter, or semantic control
  activation within the same login form or container as actual login intent.
  Native submission and Enter do not require a control label.
- A Click uses the existing raw `detailedAdvanceControl` observation for the
  exactly clicked actionable control in the same locally scoped credential
  container. Rust derives credential evidence from the same captured
  fields/history.
  - A semantic submit or scoped activation may qualify, including Continue,
    Next, localized, or icon-only controls without an English login label.
  - Apply the existing auxiliary, reveal, cancel, reset, recovery, registration,
    and destructive-control vetoes. Unsupported ambiguous controls remain
    ineligible; this does not guarantee recognition of every language or icon.
- Support dynamically inserted login forms and current-password fields whose
  visibility toggle changes their input type.
- Typing, focus, or filling alone does not capture a submitted login.
- Exclude newsletter, search, registration, password-change, and multiple-password
  confirmation structures from generic login capture. Registration follows the
  sign-up capture below.
- Capture scoped candidate values and raw intent, field/history metadata, time,
  URL, auth presence, and bounded control labels synchronously in the trusted
  event handler.
- Send that capture in the first Plan message before the submitting document
  unloads. Do not wait for a classifier reply before sending the values.
- Background/offscreen owns the received request across the originating
  document's unload. Rust classifies and selects the credential before existing
  memory-only `Map` staging. Preserve the origin/tab/frame/grant/TTL scope and
  explicit Save consent; add no storage, retry, or recovery path.

- **Prohibited:** stage a password from typing alone or combine an Enter event
  in a search box with a password elsewhere. Wait for a classifier reply in the
  submitting document before sending credential values, losing them on unload.
  Capture page facts only after navigation and treat them as the baseline.
  Treat a reveal, cancel, reset, or ambiguous control as submit intent merely
  because it is near a password field.
- **Required:** capture a trusted submit in its dynamically inserted login
  container, including a visible current-password field. A clicked Continue,
  localized, or icon-only control qualifies only through its scoped semantic
  advance observation and Rust's Login classification after the vetoes.
  Send scoped values and that moment's raw facts in the first Plan message
  before unload. Background/offscreen retains ownership while Rust classifies
  and selects before staging; registration is never captured as a Login.

#### Capture a submitted sign-up

- Rust classifies a trusted native submission, Enter in a selected field, or a
  scoped control click as a sign-up when the scope has no current-password or
  one-time-code field and holds either:
  - one new password: an `autocomplete="new-password"` field, or a single
    password field submitted with registration wording (`Sign up`,
    `Create account`, `Register`) on the control, form identity, or route; or
  - a password and a confirmation whose captured values are byte-identical and
    nonempty.
- Rust compares the first-Plan captured values only to pair the confirmation.
  It returns indices, keeps no value bytes, and the WASM edge wipes its copy.
- The account identifier is the sole `autocomplete="username"` field, or else
  the nearest writable username-shaped field before the password. Without one,
  nothing is captured.
- A sign-up click admits registration wording and keeps the provider, reveal,
  recovery, cancel, and destructive vetoes.
- The capture stages as a `SubmittedLogin` source with `captured_workflow`
  Signup and follows the submitted-login outcome, consent, scope, and lifetime
  rules below. Explicit authentication no longer carries sign-up.

- **Prohibited:** stage a sign-up whose confirmation differs, offer Save on the
  sign-up page before a qualifying outcome, or treat `Sign up with Google` as
  the submitting control.
- **Required:** an email, password, and identical confirmation submitted with
  `Create account` (including a scripted button outside a `<form>`) produce
  **Save this login?** once the page leaves the sign-up form under the same
  evidence a submitted login needs.

#### Classify fresh outcome evidence

- Rust owns the typed eligibility states `Eligible`, `Waiting`, `Rejected`, and
  `Expired` in `LoginSaveOutcomeDecision`.
- A same-origin document transition or URL/history transition may qualify.
  - Require stable absence of authentication fields for at least 750 ms.
  - Reject an auth error, OTP, CAPTCHA, or manual checkpoint.
  - Authenticated UI is optional corroboration for this transition path.
- Evaluate fresh eligible evidence before applying the waiting timeout.
  The existing 8,000 ms budget bounds `Waiting` for outcome evidence from the
  original capture, including the 750 ms stability interval.
- A DOM-only mutation without a route transition requires a newly classified
  authenticated affordance compared with the capture baseline.
  - Removing, hiding, toggling, or disabling fields alone remains `Waiting`.
  - A page with neither a route transition nor a new authenticated affordance
    remains `Waiting`.
- Reject generic iframe outcome evidence. Retain the existing bounded
  explicit-marker login path through its Rust classifier.
- Reclassify fresh page evidence before showing a prompt and again at explicit
  Save. A stale eligible observation does not authorize a later write.
- Preserve the captured workflow in outcome classification. A captured Login or
  Signup may qualify; password change, OTP, and manual-checkpoint evidence does
  not.
- Keep the original capture baseline unchanged after offering Save. The existing
  two-minute offer TTL governs consent and Save lifetime; the waiting budget
  does not expire an otherwise eligible offer while the user reads it.

- **Prohibited:** field removal on the same route, an already-present account
  link, or an unrelated success marker makes a login eligible. An iframe or
  an OTP challenge supplies generic evidence. A previously eligible page saves
  after a fresh auth error appears.
- **Required:** a same-origin history transition with auth fields absent for
  750 ms may offer Save when no checkpoint remains.
  A same-route mutation qualifies only with a newly classified authenticated
  affordance. Recheck at Save; an auth error rejects the write. If fresh evidence
  remains insufficient after the waiting budget, produce `Expired`.

#### Consent and credential mutation

- Require explicit Save consent before any durable credential write.
- Rust owns create, update, and identical-credential suppression through the
  unlocked vault session. Preserve the password's exact bytes from capture
  through commit.
- `NookVaultManager` reclassifies the fresh `LoginSaveOutcomeObservation` in
  Rust before writing. A TypeScript eligibility guard alone is insufficient.
- Keep passwords out of the HUD and sensitive logs.

- **Prohibited:** an eligible opportunity automatically writes a credential,
  or normalizing password whitespace suppresses a changed password.
- **Required:** offer Save and wait for explicit approval. The Rust manager
  reclassifies fresh eligibility before creating or updating the credential.
  Its exact password bytes determine change; an identical credential causes
  no write. Reading an eligible prompt for more than eight seconds still permits
  Save while fresh evidence qualifies within the existing two-minute TTL.
  Lock or expiry rejects that Save.

#### Pending credential scope and lifetime

- Authorize each pending credential using sender-derived origin, tab, and frame.
- A captured document may navigate within the same origin while retaining that
  tab/frame scope. Another tab or frame cannot load, commit, or clear it.
- Keep the existing offscreen plaintext `Map` staging memory-only with its
  two-minute TTL. Clear it on lock, expiry, dismissal, and replacement.
- Persist no plaintext credential or sensitive log. Add no recovery path for
  an unavailable pending credential.

- **Prohibited:** a second tab on the same origin loads, commits, or clears the
  first tab's pending credential. Browser storage retains its plaintext after
  dismissal or expiry.
- **Required:** the captured tab/frame may continue after a same-origin
  document navigation. Reject another sender's pending operations. Lock,
  expiry, dismissal, or replacement clears the memory-only staged credential.

#### Ephemeral wire rollout

- Extend the Rust-owned `ExtensionSessionRequest` wire with required sender
  `tab_id`/`frame_id`, the existing origin, and initial/pending offer metadata.
- The first Plan carries top-level `capturedValues` through the existing
  sensitive-array copy/wipe path. Its scalar `username`/`password` fields serve
  only the explicit-authentication pre-handler candidate.
- `capture` carries raw intent, fields/history, submission time, URL, bounded
  controls, and explicit-candidate presence. Rust validates counts, bounds, and
  origin before selecting values and deriving baseline source/workflow.
- The Rust-derived capture baseline retains `submitted_at` as
  `CompanionEpochMilliseconds`, validated HTTP(S) `submitted_url`,
  `initial_auth_fields`, and bounded control labels.
- `LoginSubmissionIntent` carries raw context as
  `AuthenticationPageObservationFacts`. Rust derives the canonical
  `AuthenticationWorkflowKind` from the same accumulated field/history
  observations plus that context. Classification returns the canonical workflow
  and capture source. Outcome observations retain the captured workflow.
- Offer metadata pairs the Rust-derived baseline source with a non-secret
  selection: submitted-login field indices or the explicit-authentication
  candidate kind. Rejected captures produce no selection.
- Expose the additive Rust classifier exports through the typed WASM boundary.
  Content scripts supply observations; TypeScript does not decide eligibility.
- Roll out the current extension and runtime together. Do not accept old wire
  shapes through compatibility defaults.
- No durable vault schema or storage migration is required: the changed wire
  and pending metadata are ephemeral. Preserve the existing encrypted vault
  representation and memory-only staging lifecycle.

- **Prohibited:** default missing sender context in an old request, duplicate
  the classifier in TypeScript, or persist staged plaintext as a migration.
  Reuse the Plan's scalar pre-handler candidate as the generic login credential
  instead of Rust's selection from the scoped captured array.
- **Required:** use the current typed request and Rust classifiers together.
  The first Plan copies and wipes the sensitive array through its existing
  path. Rust validates the capture and selects its credential before staging.
  Reject an old request shape and require a fresh current-runtime interaction;
  durable vault storage needs no migration.

### Focused credential opportunities

Accepted slice: retain general URL, page-context, and detected-form recognition.
When whole-page detection is inconclusive, mouse click or keyboard focus on a
Rust-recognized username, email, or current-password field shows the existing Pilot
widget. Rust/WASM owns semantic roles and the typed credential opportunity.
Content scripts report interaction and render that opportunity.

#### Credential eligibility

Ambiguous, unrelated, newsletter, search, OTP, and new-password inputs do not
qualify. Existing signup and password generation remain unchanged.

- **Prohibited:** focus on a new-password, newsletter, search, OTP, unrelated,
  or ambiguous input offers the focused login-fill path.
- **Required:** those inputs remain ineligible. Focus on a recognized
  current-password field may show Pilot; a signup new-password field remains
  eligible only for its existing explicit password-generation flow.

#### Login and recovery context

A CSS-reset wrapper name alone does not classify a password-reset ceremony.
Genuine password-reset and recovery semantics remain distinct from login.

- **Prohibited:** a CSS-reset wrapper turns an email-first login into recovery,
  or the focused login path reclassifies a genuine password-reset ceremony.
- **Required:** the wrapper alone does not change login classification.
  Genuine reset or recovery evidence retains its existing ceremony semantics.

#### Focused selection and target lifetime

- Focus or click alone never fills a field or submits a form.
- When interaction is the sole evidence, Continue opens the existing
  origin-matched credential picker. Explicit selection permits filling only
  the retained exact field and grants no submission authority.
- Preserve that target while focus moves into the widget or picker.
  Invalidate it if the field is removed, disabled, or changes semantic role,
  or if the page origin changes. Existing lock, expiry, cancellation, and
  teardown cleanup also clear the target.

- **Prohibited:** keyboard focus on an inconclusive email-first login fills
  nearby fields or submits after the user selects a login. Moving focus into
  the picker loses the target or selects another field. A removed, disabled,
  role-changed, or different-origin target remains usable after revalidation.
  Lock, expiry, cancellation, or teardown leaves that target available.
- **Required:** focus shows Pilot without filling. Continue opens its existing
  picker; a selected origin-matched login fills only the retained email field
  after revalidation, even while the picker holds focus. Removal, disabling,
  semantic-role change, origin change, lock, expiry, cancellation, or teardown
  invalidates the target, so no field is filled from that retained opportunity.

#### Normally detected forms

A normally detected form retains its explicit picker and full-form fill/submit
behavior with existing origin/workflow revalidation.
The [Google two-step login](#google-two-step-login) requirement below defines
the narrow selection-authorized username-advance exception.

- **Prohibited:** the focused-field limit restricts an independently detected
  login form to one field or removes its explicitly approved submit action.
- **Required:** explicit selection for that detected form retains normal
  full-form filling and separately approved submission after revalidation.

This interaction path is limited to the accepted credential opportunity.
It introduces no separate UI or speculative recovery capability.

### Google two-step login

Accepted requirement: explicit saved-login selection on
`https://accounts.google.com/v3/signin/identifier` authorizes the following
sequence only when the username-only login flow is independently detected.

1. Fill the selected login's username and activate Google's Next control.
2. On the observed Google password challenge, fill that same selected item's
   password once. Support this continuation when the user manually clicks Next
   after selection as well.
3. Require an explicit user action for final password submission.

This exception authorizes only Google's username advance after selection.
It grants no generic automatic submission. A focused-only credential
opportunity remains exact-field fill-only.

- **Prohibited:** selecting a login on Google's identifier step automatically
  submits the later password, chooses another saved login, or grants the same
  continuation to a focused-only opportunity or another site's login.
- **Required:** selection fills the Google username and advances with Next.
  Whether Pilot or the user activates Next, the observed password challenge
  receives the selected item's password once. Final submission awaits explicit
  user action. A focused-only selection fills only its retained exact field.

#### Selected login lifetime

- Between steps, retain only the selected opaque item identity and bounded
  authorization, origin, tab, frame, and document context.
- Reuse existing runtime revalidation before revealing and filling the password.
- Clear the continuation on lock, expiry, cancellation, or teardown.
  Changed source or credential context also clears it, including a user account
  change.
- Keep plaintext limited to each immediate fill. Do not persist credentials,
  log sensitive data, or introduce generic recovery behavior.

- **Prohibited:** retain the decrypted credential between Google's steps or
  continue after lock, expiry, cancellation, teardown, or a context change.
- **Required:** retain only the opaque selection and its bounded context.
  Revalidate before the password fill. A vault lock or user account change before
  the challenge clears that continuation without revealing or filling the password.

### Popular-site detection coverage

CI does **not** hit live third-party login pages. Coverage is data-driven:

1. Catalog: [`nook-core/data/popular_login_sites.json`](../../../../../nook-platform/nook-core/data/popular_login_sites.json)
   — exactly **1000** password-manager-relevant destinations (`id`, `family`,
   `loginUrl`, `hosts`, `rank`). Thin index only—not duplicated DOM fixtures.
2. Shared shell templates: `nook-web-extension/e2e/mock-auth/fixtures/templates/*.json`
   — **unique** structural auth DOM shapes and quirks (email+password,
   email-first, username-first, tel/phone shells, member/employee/account id,
   PIN, password-then-OTP, enterprise SSO email, Microsoft/Google/Apple
   families, brand specials such as Facebook `aria-hidden-ancestor`). Identical
   shells are never copied per brand.
3. Site→template map: `nook-web-extension/e2e/mock-auth/fixtures/site-shells.json`
   — every catalog id points at a template (`source: capture | research`).
4. Renderer: mock-auth `/template/:id` (unique shells) and `/site/:id`
   (catalog id → template). Legacy paths (`/facebook`, `/google`, …) still
   resolve.
5. Capture / research (local/agent only):
   `expand-popular-login-1000.mjs` rebuilds the catalog map;
   `capture-login-shell.mjs` can open live `loginUrl`s to promote **new**
   shapes into templates. Bot-blocked sites stay on research mappings. CI
   never hits live third parties.
6. Automated gates: catalog length 1000 + unique ranks/ids; every id maps to
   an existing template; Vitest + extension e2e over **each unique template**
   (not one e2e visit per catalog id).

The catalog selects detection fixtures only. Credential eligibility follows
[general login website matching](#general-login-website-matching) independently
of catalog membership.

### General login website matching

Login matching applies to any site without a site allowlist or brand-family
catalog. Rust owns the shared policy used by login metadata listing, full and
focused credential reveal, and save/update candidate planning.
Matching eligibility still requires explicit user selection before filling.

- Compare the full canonical website hosts first. Preserve `www` and private
  tenant labels in matching identity; display-host formatting is separate.
- If the canonical hosts differ, match only when both have the same
  registrable domain under the maintained Public Suffix List (PSL).
- Apply ICANN and PRIVATE rules, including wildcard and exception rules.
  Unknown suffixes use the standard PSL default wildcard rule.
- Hosts without a registrable domain, including single-label hosts such as
  `localhost` and IP addresses, match only by exact canonical host equality.
- Apply the comparison in both directions across root, subdomain, and sibling
  hosts. Do not admit aliases across different registrable domains.

- **Prohibited:** require `example.com` to appear in a popular-site catalog
  before offering its saved login on `login.example.com`, or offer that login
  only when the saved host is the root.
- **Required:** match `example.com`, `login.example.com`, and
  `account.example.com` in either direction. Match `a.example.unknown` with
  `b.example.unknown` through the default PSL rule. Match `localhost` or an IP
  address only with the same canonical host.

The registrable-domain boundary keeps unrelated private tenants separate.
An exact host match remains eligible even when no registrable domain exists.
Host comparison retains the current parsed-host behavior regardless of scheme;
this requirement does not expand accepted URL schemes.

- **Prohibited:** merge `a.github.io` with `b.github.io`, or strip `www` before
  comparing `www.github.io` with `github.io`. Treat `microsoft.com` and
  `login.microsoftonline.com`, or `vk.com` and `vk.ru`, as one login site.
- **Required:** keep those pairs ineligible. PRIVATE PSL rules preserve tenant
  boundaries; different registrable domains receive no brand exceptions.
  Metadata listing, credential reveal, and save/update planning use that same
  decision.

### In-Page HUD

When a likely login flow is present, the content script may show a Nook-owned
auth HUD near the top-right of the viewport. The HUD follows the same
icon → title → description → primary action pattern as the extension device
form so every site gets a universal authentication surface instead of forcing
users through site-specific login chrome.

The gate must:

- be visibly Nook-owned and keyboard accessible;
- be draggable so the user can move it away from site chrome;
- support collapsing to a compact chip (the Nook mark beside the step count,
  nothing overlapping it) and expanding again;
- preserve current/total progress in the compact state and accessible label;
  - For the confirmed no-matching-login state below, omit the checklist and
    step count from the expanded panel, compact chip, and accessible label.
- support dismissal without blocking the host page;
- show the requesting hostname, Rust-classified workflow, current step, and
  manual takeover without exposing a username, password, TOTP code, setup key,
  recovery code, or provider credential;
- offer one primary Sign in with Nook action, except for the confirmed
  no-matching-login state below. It lists matching logins for the page
  origin. Reveal one credential after explicit choice and fill a detected
  form. Require explicit submission approval except for the
  [selected Google username advance](#google-two-step-login).
  When locked, show the [connect-first vault gate](#connect-first-vault-gate)
  Unlock action, which opens the side panel. The user decided that Unlock
  opens the side panel rather than the authentication tab. After unlock,
  require a fresh Continue click with existing origin/workflow revalidation
  before any page interaction;
- keep the Pilot panel to that one action. Open vault lives in the extension
  side panel, except for the Open Nook replacement below. The close button is
  how the person takes over the page;
- never request a vault key, recovery secret, or provider credential;
- never silently fill or submit;
- when more than one login matches the page origin, open an extension-owned
  searchable login picker inside the existing right-side Pilot panel, using the
  dedicated extension-origin `login-picker/index.html` document;
  - show usernames and host/vault labels only inside that document;
  - keep those labels out of the host-page DOM;
  - show explicit search, loading, empty-result, and error states;
  - return only the selected opaque item identity to the content script;
  - continue through the existing origin/workflow revalidation and explicit
    fill/submit operation, subject to the focused-field limit above;
  - preserve existing lock, expiry, cancellation, and teardown cleanup;
- for OTP challenges, open the extension-owned searchable 2FA picker and keep
  issuer/account labels out of the host-page DOM;
- open a browser-native or extension-controlled authorization surface when the
  extension is locked;
- open Simple Vault for full search, creation, editing, and settings.

When `ContinueWithNook` has a confirmed `NoMatchingCredential` presentation,
show the localized title **No saved login for this site**. Explain that the
person can add a login in Nook. Replace Sign in with one primary **Open Nook**
action through the existing configured Simple Vault route. A failed open
remains visible in Pilot. Vault creation and editing stay in Simple Vault.

- **Prohibited:** show Ready to sign in or a 1/3 checklist when no saved login
  matches. Treat an unknown, loading, locked, or unavailable result as zero
  matches, or claim that the vault is empty.
- **Required:** for confirmed zero matches on `ContinueWithNook`, show the
  site-specific message and Open Nook without progress indicators. Preserve
  the existing presentation for positive matches, unresolved results, and
  other workflow actions.

The inline login picker keeps its existing `requestId` out of the iframe URL
and host-page DOM. Initialization sends it only to the retained child window.
The pending request binds the actual Chrome tab, parent frame/document, and
picker frame/document identities.

- **Prohibited:** put account labels or the request ID in host-page markup, or
  open a separate native login chooser after Continue.
- **Required:** embed the isolated login document in the current Pilot panel
  and return the chosen opaque identity through the bound request.

The temporary pending-login session shape now requires `parentDocumentId` and
`pickerDocument` binding state. Previous process/version records missing these
fields fail closed and are cleared by the existing session lifecycle.
Expired requests remain unavailable. This change needs no durable vault schema
migration and introduces no compatibility or recovery path.

- **Prohibited:** accept an older pending record without its document bindings.
- **Required:** reject and clear that record, then require a fresh Continue
  interaction for a new bound request.

An injected DOM widget is not a trusted place for primary authentication because
the host page can imitate it. Passkey authorization stays browser-native or in
an extension-owned document outside the page, such as the side panel or the
authentication tab. Pilot may propose Create/Use passkey from Rust policy after
an unlocked vault match or a page passkey-control hint. Approval only starts
the WebAuthn ceremony of the site, so the existing consent chooser remains the
user-presence gate. Silent create/assert and automatic submit stay out of
scope. See
[passkey-manager.md](../architecture/passkey-manager.md).

### Connect-first vault gate

Accepted requirement: without a connected vault, no widget flow offers an
action that cannot complete. One presentation decision, `WidgetVaultGate`,
covers the workflow, enrollment, focused-field, and personal-fill widgets.

- **No connected vault**
  - The widget shows **Connect Nook to your vault**, a one-line reason,
    **Connect vault**, and **Not now**.
  - It offers no Sign in, fill, save, passkey, or authenticator action.
- **Locked vault**
  - The widget shows **Unlock Nook to continue**. Unlock opens the side panel.
- **No vault needed**
  - Take over and Generate password stay available.

Connect vault reuses the existing pairing path:

1. The widget asks the service worker to open the authentication tab with the
   pair intent. The worker connects nothing itself; approval follows
   [first run and approval](#first-run-and-approval).
2. The worker chooses a normal window.
   - A tab in a normal window uses its own window.
   - A tab in a `popup` window, such as a provider's sign-in popup, uses the
     opener's window. Otherwise it uses the last focused normal window, else a
     new normal window. The popup never receives a tab.
   - If no window opens, the widget shows the failure as an alert.
3. After the approved pairing refreshes the page widgets, the worker focuses
   the originating tab and its window once.
4. The widget renders as connected and offers the original action.
   - A widget started from a focused field offers that field's action again
     without another focus.
   - The action is offered, never run automatically.

The worker keeps the originating tab in memory only. A worker restart or an
expired connect leaves nothing to refocus.

### Personal picker document

The personal fill record chooser is the extension-origin
`personal-picker/index.html` document. It accepts one initialization message
from its parent window. It reads its strings through `chrome.i18n`. The Chrome
locale build emits them from the shared catalog's `extension.personal_picker`
section. The page therefore loads no WASM.

## Device-Key And Storage Boundary

### Paired-vault identity label

Each stored pairing grant carries `identityLabel`, the name of the identity
the vault belongs to, taken from the web app's identity snapshot at approval.
It is display-only and carries no authority: it groups vaults in the companion
home and names the identity in each This site section of the side panel. The
field is additive and decoded with a serde default, so grants stored before it
existed read back with an empty label and need no migration. Re-pairing the
vault records the label. Approvals from a web app that predates the field are
admitted with an empty label.

### Identity membership

The extension is a member device of each identity it connects, the way a new
phone or computer is.

- **Join:** The web app adds the extension's app key to the keyring by the
  keys its connect request carried (`add_identity_member`): Rust checks the
  app id against the public key and encrypts every vault's DEK at its current
  epoch to it. The approval carries the keyring's control log; the offscreen
  session completes the join from it (`join_identity_from_log`), so the key's
  local identity takes the keyring's id. It then opens each vault from the
  records the approval carried (`connect_identity_vault_from_records`) and
  enrolls in it; no vault is paired first. No sync provider is needed; a
  keyring vault this browser does not hold arrives through the keyring's
  providers. The first vault the extension pairs becomes the one it fills
  from; later ones join the list.
- **Keyring record:** The extension stores the keyring it joined beside its
  vault grants: the keyring's id and name, its app key there, and the approved
  scopes. The side panel lists it, with an empty slot while it has no vault,
  and the unlock refresh pairs the keyring's vaults under it.
- **Providers:** The approval carries the keyring's remote providers, sealed
  in Rust to each other app of the keyring (`keyring_provider_shares`); the
  extension takes the copy sealed to its key (`take_keyring_provider_shares`).
  A vault brings no providers of its own. The extension never sets up a
  provider itself.
  - **Later changes:** After the web app saves its providers, Rust
    (`keyring_provider_shares`) seals its remote providers to each other app
    of the keyring, with each member's key from the keyring's log. The web
    app sends them to the installed extension directly
    (`nook:extension-keyring-providers`); a browser with no extension, or a
    keyring with no other app, sends nothing.
  - **Taking them:** The service worker admits only Simple Vault senders.
    Rust (`take_keyring_provider_shares`) keeps the copy sealed to an app key
    the extension holds, locked or not, and refuses plaintext credentials.
    Those providers replace that key's remote providers, so an added provider
    arrives and a removed one goes; browser-local rows stay.
  - **Failure:** A hand-over the extension does not acknowledge shows an
    error on the website. The website's save stands, and the next provider
    change sends the whole set again.
- **Later vaults:** Each unlock in the side panel or the authentication tab
  refreshes the unlocked identity, under the keyring the extension joined;
  a keyring joined with no vault pairs its first ones here. The extension unions the identity's log
  with every sync provider that replicates it. It then pairs each vault the
  identity grants it and it holds no grant for. Rust
  plans the vaults (`IdentityVaultPairingPlan`); vaults the identity has not
  granted it yet are reported, not skipped. The same refresh reads every
  vault the extension already holds again through the keyring's first
  provider it can open, so changes from the keyring's other apps arrive
  without the web app open. A failed refresh or vault shows an error and
  pairs nothing further. A keyring with no sync provider has nothing to
  refresh through: vaults created after the join reach the extension once
  the keyring has one.
  - The refresh reply names provider ids only. The identity's provider stays
    saved in the session, so no credential travels to the service worker.
  - A local folder belongs to the web app's origin, so the extension opens
    no vault through one.
- **One key per identity:** The identity directory binds one app key to one
  local identity, as on the web app. Rust decides which key connects the next
  identity (`IdentityDirectory::connection_key`):
  - a key whose identity has no replicated log keeps connecting vaults itself,
    including vaults paired one by one;
  - a key of a replicated identity stages a new local identity, whose passkey
    or PIN setup creates the key the next approval is sealed to.
- **Binding:** `IdentityDirectory::invitation_binding` refuses an invite for a
  key that already belongs to another identity, and an identity another local
  key already holds, instead of merging identities.
- **Switching:** One identity is unlocked at a time. Grants keep their key's app
  id, so the authentication tab and the side panel's All connections group
  vaults by key and offer Use this identity for the others, which selects
  that identity and locks the current one. The side panel's This site
  sections name each identity and vault and offer no per-identity actions.

- **Installation key:** Create an extension-specific Nook device key instead of
  reusing or scraping the `simple.nokey.sh` browser private key.
  - Existing wire fields call it a device identity.
  - The target model treats it as a key acting for a selected virtual identity.
  - Keep its approval and revocation boundary separate to limit blast radius.
- **Runtime ownership:** TypeScript performs browser ceremonies and message
  transport.
  - Rust/WASM owns device options, PRF validation, key wrapping, authorization
    envelopes, vault validation, domain matching, and secret selection.
- **Pairing state:** Pairing metadata is not an independently usable vault.
  - Initial approval transfers the immutable encrypted event log.
  - Rust/WASM rebuilds an extension-owned projection in extension-origin
    IndexedDB.
  - Store no decrypted vault values, event-log contents, or provider credentials
    in browser-vendor storage, ordinary-site content scripts, or logs.
- **Local event bridge:** The website and extension share neither origin nor
  IndexedDB.
  - A dedicated Simple Vault content script bridges typed local-change
    notifications to the extension service worker.
  - Each notification carries the encrypted signed event-log snapshot.
  - Rust validates and idempotently merges the snapshot.
  - This supplies immediate local updates without a sync provider.
  - Sync providers remain responsible for other-device changes.
  - After provider pull, publish the resulting log through the same bridge.
  - A local update may carry an optional `encryptedSearchCatalog` string.
    It contains Rust-signed encrypted search buckets for the published vault
    snapshot and key epoch. Rust verifies that the published event history is
    complete and accepted, and that its signed heads remain current in the
    extension's log.
  - The extension's log may also contain one concurrent pairing event. It
    must have one parent in the published history and a sole `JoinApproved`
    operation matching the recipient's device ID and both public keys. Rust
    verifies the current epoch and the grants for the publisher and recipient
    before seeding a completely empty extension catalog in one transaction.
  - Existing senders can omit the field. Older receivers discard it and still
    import the signed events. The extension also imports valid events when
    this field is malformed or its catalog is rejected. The content bridge
    omits the hint when it could make the browser message exceed its size
    limit. Existing pairings and the encrypted catalog storage format support
    this rollout directly.
- **Extension unlock:** Wrap the private device key in extension-origin
  IndexedDB with WebAuthn PRF.
  - Event replication may run while it is locked.
  - Decrypting, matching, or filling requires extension-origin unlock.
  - Bind the passkey to the stable extension runtime ID, not the website origin.
- **Projection decryption:** The extension database does not need the website
  private key.
  1. The event log carries a vault-key envelope for the extension public key.
  2. The extension passkey unlocks its age device key.
  3. Rust/WASM opens the envelope and decrypts the local projection.
- **Extension metadata:** Keep non-secret grant and selected-vault status in
  WASM-managed extension-origin Rexie/IndexedDB.
  - Browser-vendor storage is not a vault persistence boundary.
- **Pairing storage:** Read and write pairing records only through Rexie.
  - Decode each record strictly; approval times are Unix milliseconds.
  - `chrome.storage.local` never holds pairing rows.
- **Separate app keys:** The website and the extension are separate apps. Each
  has its own app key and its own passkey or PIN.
  - `/extension-connect` never uses the extension's key. On a browser with no
    keyring, the website's normal first run creates the website's own app key
    with its own passkey, and the consent then approves the extension.
  - The extension's private key and event-signing seed never leave the
    extension.
- **Website-data deletion:** Do not revoke or erase the extension device.
  - Keep its encrypted projection and sync-provider grants independently paired.
  - Switch active vault only after newly validated approval.
  - Invalid approval must not reset the current unlocked session.

Each app unlocks with its own key. The website unlocks with its own passkey or
PIN and never asks the extension to unlock it. The extension unlocks from the
side panel or the shared extension authentication tab. The website must not
attempt an extension-origin WebAuthn ceremony.

Neither the launcher nor the side panel becomes a vault browser. This site
lists only the current site's logins. Website passkey prompts may list
the approved vaults and matching RP accounts returned by Rust/WASM because that
selection is scoped to one active browser ceremony.

## Website Passkeys

The page-world adapter wraps non-conditional WebAuthn `create` and `get` calls.
An isolated content script asks the service worker for eligible vaults/accounts
and renders an explicit Nook choice. Conditional mediation and unavailable or
locked Nook sessions use the original browser WebAuthn implementation.

The service worker binds each request to its exact tab, frame, sender origin,
and RP. The offscreen manager opens only a currently approved Simple Vault
grant. Rust/WASM owns the complete authenticator operation and commits the
encrypted event before a public response returns. See
[passkey-manager.md](../architecture/passkey-manager.md) for ceremony rules,
counter convergence, and the threat model.

## Consent

Consent completes only on the Simple Vault origin the extension build targets,
after normal vault unlock. Another Simple origin serves the same consent route,
but that build never opens it there and cannot receive its approval.
User-facing permissions describe actions instead of implementation details:

- suggest logins for the current website;
- fill a selected login;
- offer to save new or changed credentials;
- optionally synchronize the encrypted local extension state in the background.
- save and use website passkeys for the requesting RP.

Background sync-provider access is separate and opt-in. Provider secrets are
re-sealed for the extension device before leaving the approving vault session.

## Revocation And Failure

- Closing the side panel or the authentication tab does not lock or unpair the
  extension. The decrypted offscreen identity uses a 15-minute lease. Status,
  read, and retry operations do not renew it, and neither does closing or
  reopening the panel or tab. Reopening during
  a live lease remains unlocked. Lease expiry, explicit lock, and
  browser/context restart keep reauthentication required; this flow does not
  reduce any policy-required prompt.
- Closing the vault approval route leaves the extension paired or unpaired
  according to its persisted grant state. The side panel and the authentication
  tab reflect that state on their next status query.
- A closed, reloaded, or navigated connect tab returns the side panel's
  connect card. A protocol failure on its port returns the card with an alert.
  Nothing reconnects or retries. The grant import and its Rust/WASM validation
  are unchanged by the step port.
- A denied or malformed request adds no device and transfers no vault state.
- Pairing grant import must not persist quarantined/unauthorized event bytes.
  A rejected import (`event-log-access-not-granted`) rolls back that vault's
  local event projection so a later Approve can succeed. Simple Vault signs
  with its own durable local signer and refuses to append events the causal
  graph would quarantine; otherwise unauthorized `JoinApproved` reaches the
  extension or Approve fails as an unauthorized actor.
- A replicated `DeviceRevoked` event clears connected state, disables
  matching/filling, and removes the stale grant metadata.
- Rotation requires a new device request and approval.
- Sentinel requests fail in Rust/WASM even if UI or transport guards regress.

## Delivery Slices

- This direction replaces the vault popup with extension-owned device setup,
  keeps vault approval in Simple Vault, and establishes the in-page widget.
- The side panel replaces the toolbar action popup on one path. It brings
  in-place device setup and unlock, This site, and the service-worker Fill
  route.
- The encrypted event-log import and live website-to-extension projection are
  implemented. Extension unlock/query, sealed provider use, and independent
  background provider sync remain the next runtime slice.
- #237 owns matched-account selection and explicit fill behavior once the
  extension runtime can query its authorized encrypted state.
