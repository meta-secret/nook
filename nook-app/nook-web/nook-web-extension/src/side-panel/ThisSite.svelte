<!--
This site: the active tab's host and, for every connected identity:vault, a
section with its site-bound secrets (logins, authenticators, passkeys and API
keys) as Rust filtered them for what the page needs, or one muted line when
the vault holds none. A section of an identity other than the unlocked one is
tagged. Logins offer Fill and authenticators Fill code; passkeys and API keys
are shown only. The service worker reads the panel's active tab itself; the
panel sends only its window and, for a fill, the item's opaque id. Rows stay
in this component's memory, in Rust's order, and are dropped when the tab,
its address, the panel's visibility or the lock state changes.
-->
<script lang="ts">
  import { Button } from '../../../nook-web-shared/src/vault-app/lib/components/ui/button'
  import { tick, untrack } from 'svelte'
  import {
    AppWindow,
    Ban,
    CircleAlert,
    Globe,
    LoaderCircle,
  } from '@lucide/svelte'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import {
    ExtensionTranslationRequestKind,
    type ExtensionI18n,
    type ExtensionTranslationRequest,
    extensionLocaleCatalog,
  } from '../lib/i18n'
  import type {
    SiteSecretPageOffer,
    SiteSecretRow,
    SiteSecretSection,
  } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
  import type { ExtensionSessionDeviceState } from '../lib/nook-wasm'
  import type {
    PairedVaultGroup,
    PairedVaultSummary,
  } from '../lib/paired-vaults'
  import {
    SidePanelSiteListingKind,
    sidePanelSite,
    type SidePanelLoginFillRequest,
    type SidePanelWindowSelection,
  } from '../lib/side-panel-site'
  import ThisSiteItem from './ThisSiteItem.svelte'
  import ThisSitePageOffer from './ThisSitePageOffer.svelte'
  import {
    SidePanelChangeKind,
    SidePanelRuntime,
    SidePanelWindowKind,
    type SidePanelWindow,
  } from './side-panel-runtime'
  import {
    SidePanelIdentityRelation,
    SidePanelLockReasonKind,
    SidePanelReadFreshness,
    SidePanelReadSequence,
    SidePanelViews,
  } from './side-panel-state'
  import { ThisSiteFocus } from './this-site-focus'
  import {
    ConnectedRowKind,
    connectedRowKey,
    connectedRows,
    type ConnectedVault,
  } from './connected-rows'
  import {
    ThisSiteBodyKind,
    ThisSiteFillAction,
    ThisSiteFillActivity,
    ThisSiteFillChoiceKind,
    ThisSiteFillKind,
    ThisSiteHeadlineTone,
    ThisSiteHostKind,
    ThisSiteLiveAnnouncementKind,
    ThisSiteMemory,
    ThisSiteMemoryKind,
    ThisSiteNoticeKind,
    ThisSitePanelSignal,
    ThisSiteReload,
    ThisSiteViews,
    type ThisSiteEmptyBody,
    type ThisSiteFill,
    type ThisSiteFillOutcome,
    type ThisSiteFillSend,
    type ThisSiteSectionLabel,
    type ThisSiteSectionList,
    type ThisSiteState,
    type ThisSiteView,
  } from './this-site-state'

  type ThisSiteProps = {
    readonly i18n: ExtensionI18n
    readonly panelWindow: SidePanelWindow
    /** The paired vaults under their identities, as the panel loaded them. */
    readonly groups: readonly PairedVaultGroup[]
    /** The unlocked key, which names the current identity. */
    readonly device: ExtensionSessionDeviceState
    /** The extension locked; a Fill that found it locked says so. */
    readonly onlocked: (reason: SidePanelLockReasonKind) => void
    /** No identity is paired any more. */
    readonly onunpaired: () => void
  }

  let {
    i18n,
    panelWindow,
    groups,
    device,
    onlocked,
    onunpaired,
  }: ThisSiteProps = $props()

  const runtime = new SidePanelRuntime()
  const reads = new SidePanelReadSequence()
  const fills = new SidePanelReadSequence()
  const focus = new ThisSiteFocus()

  let site = $state<ThisSiteState>(ThisSiteMemory.initial())
  /** A Fill request on its way blocks the next, also after a drop. */
  let fillActivity = $state<ThisSiteFillActivity>(ThisSiteFillActivity.Idle)
  const absentOffer: SiteSecretPageOffer = { kind: 'Absent' }
  /** Rust's offer for the page itself, from the current listing only. */
  let pageOffer = $state<SiteSecretPageOffer>(absentOffer)
  const view = $derived(site.view)
  const fill = $derived(site.fill)
  const notice = $derived(site.notice)

  /** The heading: an icon tile, one line, and the hint a state carries. */
  type Headline = {
    readonly icon: typeof Globe
    readonly text: string
    readonly tone: ThisSiteHeadlineTone
    readonly hints: readonly string[]
  }

  const headline = $derived.by((): Headline => {
    switch (view.host.kind) {
      case ThisSiteHostKind.Named:
        return {
          icon: Globe,
          text: view.host.host,
          tone: ThisSiteHeadlineTone.Host,
          hints: [],
        }
      case ThisSiteHostKind.NoWebsite:
        return {
          icon: AppWindow,
          text: translatePlain(I18N_KEYS.ExtensionActionSiteNotWeb),
          tone: ThisSiteHeadlineTone.State,
          hints: [translatePlain(I18N_KEYS.ExtensionActionSiteNotWebHint)],
        }
      case ThisSiteHostKind.Unnamed:
        break
    }
    switch (view.body.kind) {
      case ThisSiteBodyKind.Restricted:
        return {
          icon: Ban,
          text: translatePlain(I18N_KEYS.ExtensionActionSiteRestricted),
          tone: ThisSiteHeadlineTone.State,
          hints: [],
        }
      case ThisSiteBodyKind.Loading:
      case ThisSiteBodyKind.Matches:
      case ThisSiteBodyKind.Empty:
      case ThisSiteBodyKind.NotWeb:
      case ThisSiteBodyKind.NoFillingVault:
      case ThisSiteBodyKind.Locked:
      case ThisSiteBodyKind.Failed:
        return {
          icon: Globe,
          text: translatePlain(I18N_KEYS.ExtensionActionSiteLabel),
          tone: ThisSiteHeadlineTone.State,
          hints: [],
        }
    }
  })

  function translatePlain(key: I18nKey): string {
    return i18n.t(extensionLocaleCatalog.plainExtensionTranslation(key))
  }

  /** Rust's empty-state message for what the page needs, naming the site. */
  function emptyText(body: ThisSiteEmptyBody): string {
    const request: ExtensionTranslationRequest = {
      kind: ExtensionTranslationRequestKind.SelectedWithReplacements,
      key: body.empty.message_key,
      replacements: { host: body.host },
    }
    return i18n.t(request)
  }

  /** A catalog key Rust chose. */
  function translateSelected(key: string): string {
    const request: ExtensionTranslationRequest = {
      kind: ExtensionTranslationRequestKind.Selected,
      key,
    }
    return i18n.t(request)
  }

  /** A section's identity or vault name: saved, or Rust's unnamed label. */
  function labelText(label: ThisSiteSectionLabel): string {
    switch (label.kind) {
      case 'Named':
        return label.name
      case 'Unnamed':
        return translateSelected(label.message_key)
    }
  }

  /** Whether the section's vault belongs to the unlocked identity. */
  function relation(section: SiteSecretSection): SidePanelIdentityRelation {
    const request: Parameters<typeof SidePanelViews.sectionRelation>[0] = {
      vaultStoreId: section.vault_store_id,
      groups,
      device,
    }
    return SidePanelViews.sectionRelation(request)
  }

  /** A section's caption: its vault, then its keyring when the names differ. */
  function sectionCaption(section: SiteSecretSection): string {
    const vault = labelText(section.vault)
    const keyring = labelText(section.identity)
    return keyring === vault ? vault : `${vault} · ${keyring}`
  }

  /** A connected vault's name: saved, or the unnamed label. */
  function vaultName(vault: PairedVaultSummary): string {
    return vault.vaultName
      ? vault.vaultName
      : translatePlain(I18N_KEYS.LoginVaultPickerUnnamed)
  }

  /** Every connected vault, or a keyring with none yet, in the groups'
   * order. */
  const rows = $derived(connectedRows(groups))

  /** A keyring's name, or the generic one for a keyring with none. */
  function keyringName(group: PairedVaultGroup): string {
    return group.identityLabel
      ? group.identityLabel
      : translatePlain(I18N_KEYS.ExtensionCompanionOtherVaults)
  }

  /** Its keyring's name under a connected vault, when the two differ. */
  function keyringLines({ group, vault }: ConnectedVault): readonly string[] {
    const keyring = keyringName(group)
    return keyring === vaultName(vault) ? [] : [keyring]
  }

  function groupRelation(group: PairedVaultGroup): SidePanelIdentityRelation {
    const request: Parameters<typeof SidePanelViews.identityRelation>[0] = {
      group,
      device,
    }
    return SidePanelViews.identityRelation(request)
  }

  /** Pending and success are announced from one persistent region. */
  function liveText(): string {
    const announcement = ThisSiteViews.liveAnnouncement(fill)
    switch (announcement.kind) {
      case ThisSiteLiveAnnouncementKind.Announced:
        return translatePlain(announcement.key)
      case ThisSiteLiveAnnouncementKind.Silent:
        return ''
    }
  }

  async function replace(next: ThisSiteView): Promise<void> {
    const place = focus.place()
    site = { ...site, view: next }
    await tick()
    focus.restore(place)
  }

  function showFill(next: ThisSiteFill): void {
    site = { ...site, fill: next }
  }

  function showNotice(next: ThisSiteNoticeKind): void {
    site = { ...site, notice: next }
  }

  /** Tell the panel what This site learned; it re-reads its own state. */
  function signal(next: ThisSitePanelSignal): void {
    switch (next) {
      case ThisSitePanelSignal.None:
        return
      case ThisSitePanelSignal.Locked:
        onlocked(SidePanelLockReasonKind.None)
        return
      case ThisSitePanelSignal.FillLocked:
        onlocked(SidePanelLockReasonKind.FillLocked)
        return
      case ThisSitePanelSignal.Unpaired:
        onunpaired()
        return
    }
  }

  /** List the active tab's logins again, dropping what was shown. */
  async function load(): Promise<void> {
    const read = reads.begin()
    pageOffer = absentOffer
    await replace(ThisSiteViews.loading())
    switch (panelWindow.kind) {
      case SidePanelWindowKind.Resolving:
        return
      case SidePanelWindowKind.Unknown:
        await replace(ThisSiteViews.failed())
        return
      case SidePanelWindowKind.Known:
        break
    }
    const selection: SidePanelWindowSelection = { windowId: panelWindow.id }
    const listing = await sidePanelSite.list(selection)
    switch (read.freshness()) {
      case SidePanelReadFreshness.Stale:
        return
      case SidePanelReadFreshness.Current:
        break
    }
    const outcome = ThisSiteViews.listing(listing)
    pageOffer =
      listing.kind === SidePanelSiteListingKind.Ready
        ? listing.listing.page_offer
        : absentOffer
    await replace(outcome.view)
    signal(outcome.signal)
  }

  /** Sends the row's fill request and maps its answer to what the row shows. */
  async function sendFill(
    request: ThisSiteFillSend,
  ): Promise<ThisSiteFillOutcome> {
    const fillRequest: SidePanelLoginFillRequest = {
      windowId: request.windowId,
      itemId: request.item,
    }
    switch (request.action) {
      case ThisSiteFillAction.Login: {
        const answer = await sidePanelSite.fill(fillRequest)
        const loginAnswer: Parameters<typeof ThisSiteViews.fill>[0] = {
          kind: answer.kind,
          item: request.item,
        }
        return ThisSiteViews.fill(loginAnswer)
      }
      case ThisSiteFillAction.Code: {
        const answer = await sidePanelSite.fillCode(fillRequest)
        const codeAnswer: Parameters<typeof ThisSiteViews.codeFill>[0] = {
          kind: answer.kind,
          item: request.item,
        }
        return ThisSiteViews.codeFill(codeAnswer)
      }
    }
  }

  async function fillItem(row: SiteSecretRow): Promise<void> {
    const choice = ThisSiteViews.fillChoice(row)
    switch (choice.kind) {
      case ThisSiteFillChoiceKind.ViewOnly:
        return
      case ThisSiteFillChoiceKind.Fills:
        break
    }
    switch (fillActivity) {
      case ThisSiteFillActivity.Running:
        return
      case ThisSiteFillActivity.Idle:
        break
    }
    switch (panelWindow.kind) {
      case SidePanelWindowKind.Resolving:
      case SidePanelWindowKind.Unknown:
        return
      case SidePanelWindowKind.Known:
        break
    }
    const item = ThisSiteViews.itemId(row)
    const read = fills.begin()
    fillActivity = ThisSiteFillActivity.Running
    showNotice(ThisSiteNoticeKind.None)
    const pending: ThisSiteFill = {
      kind: ThisSiteFillKind.Pending,
      item,
      action: choice.action,
    }
    showFill(pending)
    const send: ThisSiteFillSend = {
      action: choice.action,
      item,
      windowId: panelWindow.id,
    }
    const outcome = await sendFill(send)
    fillActivity = ThisSiteFillActivity.Idle
    switch (read.freshness()) {
      // The list it came from was dropped: its answer shows nowhere.
      case SidePanelReadFreshness.Stale:
        return
      case SidePanelReadFreshness.Current:
        break
    }
    showFill(outcome.fill)
    showNotice(outcome.notice)
    switch (outcome.reload) {
      case ThisSiteReload.List:
        void load()
        break
      case ThisSiteReload.None:
        break
    }
    signal(outcome.signal)
  }

  function fillRow(row: SiteSecretRow): void {
    void fillItem(row)
  }

  function changed(change: SidePanelChangeKind): void {
    const request: Parameters<typeof ThisSiteMemory.changed>[0] = {
      state: site,
      change,
    }
    const result = ThisSiteMemory.changed(request)
    switch (result.memory) {
      case ThisSiteMemoryKind.Dropped:
        // A dropped list also drops any answer still on its way.
        reads.invalidate()
        fills.invalidate()
        pageOffer = absentOffer
        site = result.state
        break
      case ThisSiteMemoryKind.Kept:
        break
    }
    switch (result.reload) {
      case ThisSiteReload.List:
        void load()
        return
      case ThisSiteReload.None:
        return
    }
  }

  $effect(() => {
    const followRequest: Parameters<typeof runtime.follow>[0] = {
      window: panelWindow,
      onchange: changed,
      // This site re-reads on the change itself; which tab is not needed.
      ontabactivated: () => {},
    }
    const release = runtime.follow(followRequest)
    untrack(() => void load())
    return release
  })
</script>

<!-- A page Nook does not fill still lists every connected vault, so a keyring
connected a moment ago shows at once: a letter tile, the vault's name, its
keyring's name below when the two differ, and the other-keyring tag. A keyring
with no vault yet shows as itself, its empty line below its name. -->
{#snippet connectedSections()}
  <div class="side-panel-connected">
    <h2 class="side-panel-label side-panel-connected-caption">
      {translatePlain(I18N_KEYS.ExtensionCompanionVaultsTitle)}
    </h2>
    <ul class="side-panel-connected-list">
      {#each rows as row (connectedRowKey(row))}
        <li
          class="side-panel-connected-row"
          data-testid="side-panel-connected-identity"
        >
          {#if row.kind === ConnectedRowKind.Vault}
            <span class="side-panel-vault-tile" aria-hidden="true">
              {vaultName(row.vault).slice(0, 1)}
            </span>
            <span class="side-panel-connected-copy">
              <span
                class="side-panel-connected-name"
                data-testid="side-panel-connected-vault"
              >
                {vaultName(row.vault)}
              </span>
              {#each keyringLines(row) as keyring (keyring)}
                <span class="side-panel-connected-keyring">{keyring}</span>
              {/each}
            </span>
          {:else}
            <span class="side-panel-vault-tile is-empty" aria-hidden="true">
              {keyringName(row.group).slice(0, 1)}
            </span>
            <span class="side-panel-connected-copy">
              <span
                class="side-panel-connected-name"
                data-testid="side-panel-connected-keyring"
              >
                {keyringName(row.group)}
              </span>
              <span
                class="side-panel-connected-keyring"
                data-testid="side-panel-connected-keyring-no-vaults"
              >
                {translatePlain(I18N_KEYS.ExtensionCompanionKeyringNoVaults)}
              </span>
            </span>
          {/if}
          {#if groupRelation(row.group) === SidePanelIdentityRelation.Other}
            <span class="side-panel-tag">
              {translatePlain(I18N_KEYS.ExtensionActionOtherIdentity)}
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  </div>
{/snippet}

<!-- One section per vault, in Rust's order: its name (with its keyring's
when the two differ), the other-keyring tag, then its rows or Rust's muted
empty line. -->
{#snippet siteSections(list: ThisSiteSectionList)}
  {#each list.sections as section (section.vault_store_id)}
    <div class="side-panel-site-section" data-testid="side-panel-site-section">
      <h2 class="side-panel-site-group" data-testid="side-panel-site-group">
        <span
          class="side-panel-site-group-name"
          data-testid="side-panel-site-group-name"
        >
          {sectionCaption(section)}
        </span>
        {#if relation(section) === SidePanelIdentityRelation.Other}
          <span
            class="side-panel-tag"
            data-testid="side-panel-site-other-identity"
          >
            {translatePlain(I18N_KEYS.ExtensionActionOtherIdentity)}
          </span>
        {/if}
      </h2>
      {#if 'message_key' in section.content}
        <p
          class="side-panel-note side-panel-site-vault-empty"
          data-testid="side-panel-site-vault-empty"
        >
          {translateSelected(section.content.message_key)}
        </p>
      {:else}
        <ul class="side-panel-logins">
          {#each ThisSiteViews.sectionRows(section.content) as row (`${row.item_id.vault_store_id}:${row.item_id.secret_id}`)}
            <ThisSiteItem
              {i18n}
              {row}
              vault={labelText(section.vault)}
              count={list.count}
              {fill}
              activity={fillActivity}
              onfill={fillRow}
            />
          {/each}
        </ul>
      {/if}
    </div>
  {/each}
{/snippet}

<section
  class="side-panel-section"
  aria-labelledby="side-panel-site-heading"
  data-testid="side-panel-site"
  data-body={view.body.kind}
  {@attach focus.attachSection}
>
  <h1
    id="side-panel-site-heading"
    class="side-panel-site-heading"
    data-tone={headline.tone}
    tabindex="-1"
    {@attach focus.attachHeading}
  >
    <span class="side-panel-sr-only">
      {translatePlain(I18N_KEYS.ExtensionActionSiteLabel)}
    </span>
    <span class="side-panel-site-tile" aria-hidden="true">
      <headline.icon size={16} />
    </span>
    <span class="side-panel-site-heading-copy">
      {#if view.host.kind === ThisSiteHostKind.Unnamed}
        <span class="side-panel-site-host">{headline.text}</span>
      {:else}
        <span class="side-panel-site-host" data-testid="side-panel-site-host">
          {headline.text}
        </span>
      {/if}
      {#each headline.hints as hint (hint)}
        <span class="side-panel-site-hint">{hint}</span>
      {/each}
    </span>
  </h1>
  <p class="side-panel-sr-only" aria-live="polite" aria-atomic="true">
    {liveText()}
  </p>

  {#if notice !== ThisSiteNoticeKind.None}
    <div class="side-panel-site-status">
      <p
        class="side-panel-site-status-failed"
        role="alert"
        data-testid="side-panel-site-note"
        data-note={notice}
      >
        <CircleAlert size={14} aria-hidden="true" />
        {translatePlain(ThisSiteViews.noticeKey(notice))}
      </p>
    </div>
  {/if}

  <ThisSitePageOffer {i18n} offer={pageOffer} {panelWindow} />

  {#if view.body.kind === ThisSiteBodyKind.Loading}
    <div class="side-panel-site-status" role="status">
      <p>
        <LoaderCircle size={14} class="side-panel-spin" aria-hidden="true" />
        {translatePlain(I18N_KEYS.ExtensionActionSiteLoading)}
      </p>
    </div>
  {:else if view.body.kind === ThisSiteBodyKind.Matches}
    {@render siteSections(view.body)}
  {:else if view.body.kind === ThisSiteBodyKind.Empty}
    <div class="side-panel-site-status" data-testid="side-panel-site-empty">
      <p class="side-panel-site-status-lead">{emptyText(view.body)}</p>
      {#if 'message_key' in view.body.empty.hint}
        <p>{translateSelected(view.body.empty.hint.message_key)}</p>
      {/if}
    </div>
    {@render siteSections(view.body)}
  {:else if view.body.kind === ThisSiteBodyKind.NotWeb}
    {@render connectedSections()}
  {:else if view.body.kind === ThisSiteBodyKind.Restricted}
    {@render connectedSections()}
  {:else if view.body.kind === ThisSiteBodyKind.NoFillingVault}
    <div
      class="side-panel-site-status"
      data-testid="side-panel-site-no-filling"
    >
      <p>{translatePlain(I18N_KEYS.ExtensionActionSiteNoFillingVault)}</p>
    </div>
    {@render connectedSections()}
  {:else if view.body.kind === ThisSiteBodyKind.Locked}
    <div class="side-panel-site-status" data-testid="side-panel-site-locked">
      <p>{translatePlain(I18N_KEYS.ExtensionActionSiteLocked)}</p>
      <Button
        variant="plain"
        class="side-panel-text-button"
        data-testid="side-panel-site-retry"
        onclick={() => void load()}
      >
        {translatePlain(I18N_KEYS.ExtensionActionTryAgain)}
      </Button>
    </div>
  {:else}
    <div class="side-panel-site-status">
      <p
        class="side-panel-site-status-failed"
        role="alert"
        data-testid="side-panel-site-failed"
      >
        <CircleAlert size={14} aria-hidden="true" />
        {translatePlain(I18N_KEYS.ExtensionActionSiteFailed)}
      </p>
      <Button
        variant="plain"
        class="side-panel-text-button"
        data-testid="side-panel-site-retry"
        onclick={() => void load()}
      >
        {translatePlain(I18N_KEYS.ExtensionActionTryAgain)}
      </Button>
    </div>
  {/if}
</section>
