<!-- One keyring workspace. The complete directory remains available for switching and recovery. -->
<script lang="ts">
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'

  import SimpleReleasesPage from '$lib/components/app/SimpleReleasesPage.svelte'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { ApplicationPath } from '$lib/runtime/routes'
  import { tick, untrack, type Snippet } from 'svelte'
  import {
    FolderKey,
    LogIn,
    Plus,
    RefreshCw,
    ShieldCheck,
  } from '@lucide/svelte'
  import { WorkspaceLocation } from '$lib/app/workspace-route'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { IdentityDirectoryLoadKind } from '$lib/components/devices-access/identity-directory-view'
  import { Button } from '$lib/components/ui/button'
  import IdentitiesHero from './IdentitiesHero.svelte'
  import { focusAfterRender } from '../login/focus-after-render'
  import IdentitySwitcher from './IdentitySwitcher.svelte'
  import IdentityCard from './IdentityCard.svelte'
  import IdentityDraftCard from './IdentityDraftCard.svelte'
  import UnlockedIdentityOverview from '$lib/components/identity-control/UnlockedIdentityOverview.svelte'
  import DeviceRecoveryAction from '$lib/components/DeviceRecoveryAction.svelte'
  import {
    DeviceRecoveryKind,
    DeviceRecoveryOffer,
    type DeviceRecoveryRequest,
  } from '$lib/components/device-recovery'
  import { IdentityCards } from './identity-cards.svelte'
  import {
    takeProtectionStep,
    type ProtectionSelection,
    type CloudSetupTarget,
    type ProtectionStepRequest,
  } from './protection-step'
  import {
    configured_vault_application,
    VaultApplication,
    type NookIdentityHealth,
  } from '$app-wasm'
  import {
    IdentityCardStatus,
    IdentityVaultRowState,
    VaultSetupHostKind,
    type VaultSetupHost,
    type IdentitySectionTarget,
    type IdentityVaultTarget,
    type IdentityCardView,
  } from './identity-card-model'

  let {
    vault,
    selectedStoreId = '',
    canAddVault = false,
    showCards = true,
    busy: workspaceBusy = false,
    onOpenVault,
    onNewVault = () => {},
    onSelectVault,
    onUnlockVault,
    onManageVault,
    onNewIdentity,
    onRecoverIdentity,
    onUseIdentity,
    onCardsShown = () => {},
    onClosePanels = () => {},
    currentHealth,
    onSetupCloud,
    onManageSection,
    overview,
    overviewOpen = false,
    onLock = () => {},
    onUnlock = () => {},
    unlockPanel,
    vaultExtension,
    vaultImport,
    requestPanel,
    identityPrompt,
    vaultSetup,
    vaultSetupOpen = false,
    vaultPicker,
    accessPanel,
    children,
  }: {
    vault: VaultState
    selectedStoreId?: string
    canAddVault?: boolean
    showCards?: boolean
    busy?: boolean
    onOpenVault: (storeId: string) => void
    onNewVault?: () => void
    /** A vault opened beside its card; a locked browser selects it. */
    onSelectVault?: (storeId: string) => void
    /** Unlock a vault from its panel without going into it. */
    onUnlockVault?: (storeId: string) => void
    /** One of a vault's own pages, from its panel beside the card. */
    onManageVault?: (target: IdentitySectionTarget) => void
    onNewIdentity: () => void
    /** Bring in a keyring kept on a sync provider: recover it with its
     * passkey, or ask one of its devices to let this browser join. */
    onRecoverIdentity: () => void
    onUseIdentity: (target: IdentityVaultTarget) => void
    /** Whether identity cards are on screen; the login screen then leaves
     * vault access to them instead of its own storage sheet. */
    onCardsShown?: (shown: boolean) => void
    /** Close what the page opened beside a card (New vault, an import)
     * when another panel opens there. */
    onClosePanels?: () => void
    /** How the unlocked identity is protected; its card offers the
     * checklist until every row is done, and a step opens its page
     * through `onManageSection`. */
    currentHealth?: NookIdentityHealth
    /** The vault the guided picker can connect without choosing a different one. */
    onSetupCloud?: (target: CloudSetupTarget) => void
    /** Open one of the current identity's pages from Manage on its card. */
    onManageSection?: (target: IdentitySectionTarget) => void
    /** The current identity's overview, shown beside its card. */
    overview?: Snippet<[string]>
    /** The current identity's overview is open. */
    overviewOpen?: boolean
    onLock?: () => void
    /** Unlock a locked identity with this device's passkey. */
    onUnlock?: (target: IdentityVaultTarget) => void | Promise<void>
    /** A running Sentinel quorum ceremony for `selectedStoreId`: on the
     * card that lists that vault, or on its own when no card does. */
    unlockPanel?: Snippet
    /** The browser extension for the open vault, in its panel. */
    vaultExtension?: Snippet
    vaultImport?: Snippet
    /** A request waiting on the current identity (a browser extension
     * asking to connect), beside its card. */
    requestPanel?: Snippet<[IdentityCardView]>
    /** The current identity's own unlock prompt (its PIN), on its card. */
    identityPrompt?: Snippet
    /** First-vault setup. It belongs to the current identity, or to the
     * identity about to be created when this browser has none yet. */
    vaultSetup?: Snippet<[utilities?: Snippet]>
    /** Open the setup at once (an invitation or a ceremony in progress). */
    vaultSetupOpen?: boolean
    /** Plain vault list, shown only when no identity card lists the vaults. */
    vaultPicker?: Snippet
    /** Storage setup or a restore from a sync provider, beside the current
     * card. */
    accessPanel?: Snippet
    children?: Snippet
  } = $props()

  const busy = $derived(workspaceBusy || vault.identityTransitionPending)
  const identityCards = new IdentityCards(untrack(() => vault))
  const loader = identityCards.loader
  const localVaults = $derived(identityCards.localVaults)
  const projection = $derived(identityCards.projection)
  const cardsReady = $derived(
    loader.state.kind === IdentityDirectoryLoadKind.Ready,
  )

  /** The active unlock ceremony stays on the card that owns its vault. */
  const unlockingIdentityId = $derived.by(() => {
    if (!selectedStoreId || !cardsReady) return ''
    for (const card of projection.cards) {
      const opensSelected = card.vaults.some(
        (row) =>
          row.storeId === selectedStoreId &&
          (row.state === IdentityVaultRowState.Open ||
            row.state === IdentityVaultRowState.Available),
      )
      if (opensSelected) return card.identityId
    }
    return ''
  })
  /** The card that holds the selected vault: the one that unlocks it, else
   * any card that lists it. */
  const selectedIdentityId = $derived.by(() => {
    if (unlockingIdentityId) return unlockingIdentityId
    if (!selectedStoreId || !cardsReady) return ''
    for (const card of projection.cards) {
      if (card.vaults.some((row) => row.storeId === selectedStoreId)) {
        return card.identityId
      }
    }
    return ''
  })
  const directoryFailed = $derived(
    loader.state.kind === IdentityDirectoryLoadKind.Failed,
  )
  /** Local vaults no card lists (all of them when the directory cannot be
   * read): each still opens from its own row. */
  const strayVaults = $derived(
    directoryFailed ? localVaults : cardsReady ? projection.unlistedVaults : [],
  )
  /** Stray rows have no panel beside a card, so their unlock failure and
   * this browser's key recovery show under them. */
  const strayRecovery = $derived.by(() => {
    if (vault.isAuthenticated || vault.deviceProtectionReady)
      return DeviceRecoveryKind.None
    const request: DeviceRecoveryRequest = {
      status: vault.deviceProtectionStatus,
      unlockFailed: Boolean(vault.errorMsg),
    }
    return new DeviceRecoveryOffer(request).kind
  })
  let setupHost = $state<VaultSetupHost>({ kind: VaultSetupHostKind.Pending })
  /** With several identities, the current one opens its first-vault setup
   * from its New vault row; a lone identity opens it straight away. */
  let setupOpen = $state(false)

  function currentIdentityId(): string {
    if (!cardsReady) return ''
    for (const card of projection.cards) {
      if (card.current) return card.identityId
    }
    return ''
  }

  $effect(() => {
    if (!vaultSetup) {
      setupHost = { kind: VaultSetupHostKind.Pending }
      setupOpen = false
      return
    }
    if (untrack(() => setupHost.kind) !== VaultSetupHostKind.Pending) return
    if (loader.state.kind === IdentityDirectoryLoadKind.Loading) return
    const identityId = currentIdentityId()
    if (!identityId) {
      // Between switching identities no card is current yet; the setup
      // waits for the new current card rather than standing alone.
      if (cardsReady && projection.cards.length > 0) return
      setupHost = { kind: VaultSetupHostKind.Draft }
      return
    }
    setupHost = { kind: VaultSetupHostKind.Card, identityId }
    setupOpen = untrack(() => vaultSetupOpen) || projection.cards.length === 1
  })

  $effect(() => {
    if (vaultSetupOpen) setupOpen = true
  })

  const setupIdentityId = $derived(
    setupHost.kind === VaultSetupHostKind.Card ? setupHost.identityId : '',
  )
  const setupShown = $derived(Boolean(setupIdentityId) && setupOpen)

  const cards = $derived(projection.cards)
  const switcherId = $props.id()
  function panelRequested() {
    return simpleReleaseArchive.supported &&
      !ApplicationPath.current.releaseMount &&
      new URL(window.location.href).searchParams.get('panel') === 'versions'
  }
  let versionsOpen = $state(panelRequested())

  function openVersions() {
    if (versionsOpen) return
    const url = new URL(window.location.href)
    url.searchParams.set('panel', 'versions')
    history.pushState('dashboard-versions', '', url)
    versionsOpen = true
  }

  function clearVersions() {
    if (!versionsOpen) return
    const url = new URL(window.location.href)
    url.searchParams.delete('panel')
    history.replaceState(false, '', url)
    versionsOpen = false
  }

  async function focusVersions() {
    await tick()
    simpleReleaseArchive.focusEntry()
  }

  function closeVersions() {
    if (history.state === 'dashboard-versions') history.back()
    else {
      clearVersions()
      void focusVersions()
    }
  }

  function syncVersions() {
    const previous = versionsOpen
    versionsOpen = panelRequested()
    if (previous && !versionsOpen) void focusVersions()
  }
  let previewId = $state('')
  const displayed = $derived.by(() => {
    if (setupShown) {
      const host = cards.find((card) => card.identityId === setupIdentityId)
      if (host) return host
    }
    if (unlockPanel && unlockingIdentityId)
      return cards.find((card) => card.identityId === unlockingIdentityId)
    if (previewId && !identityPrompt && !requestPanel && !accessPanel) {
      const remote = cards.find(
        (card) =>
          card.identityId === previewId &&
          card.status === IdentityCardStatus.Elsewhere,
      )
      if (remote) return remote
    }
    return (
      cards.find((card) => card.current) ||
      cards.find((card) => card.identityId === selectedIdentityId) ||
      cards.find((card) => card.status === IdentityCardStatus.Inactive) ||
      cards[0]
    )
  })

  function chooseCard(card: IdentityCardView): void {
    clearVersions()
    switch (card.status) {
      case IdentityCardStatus.Elsewhere:
        setupOpen = false
        onClosePanels()
        previewId = card.identityId
        void focusAfterRender(switcherId)
        return
      case IdentityCardStatus.Inactive:
        previewId = ''
        setupOpen = false
        onClosePanels()
        onUseIdentity(targetFor(card.identityId))
        return
      case IdentityCardStatus.Locked:
      case IdentityCardStatus.Unlocked:
        previewId = ''
        void focusAfterRender(switcherId)
        return
    }
  }

  /** A browser with no identity: first-run screens (name, restore) stand
   * alone, without the hub's hero or cards. */
  const firstRun = $derived(
    (setupHost.kind === VaultSetupHostKind.Draft ||
      (cardsReady &&
        projection.cards.length === 0 &&
        localVaults.length === 0)) &&
      configured_vault_application() !== VaultApplication.Sentinel,
  )
  /** Unlock and Manage name a vault the identity can open (the selected
   * one first), so a locked identity can be unlocked on the way. */
  function targetFor(identityId: string): IdentityVaultTarget {
    const card = projection.cards.find((each) => each.identityId === identityId)
    const openable = (card ? card.vaults : []).filter(
      (each) =>
        each.state === IdentityVaultRowState.Open ||
        each.state === IdentityVaultRowState.Available,
    )
    const row = ((...[v = openable[0]]) => v)(
      openable.find((each) => each.storeId === selectedStoreId),
    )
    const target: IdentityVaultTarget = {
      identityId,
      storeId: row ? row.storeId : '',
    }
    return target
  }

  /** With no vault open, the unlocked identity's overview is the hub's own:
   * its pages open without a vault. */
  const unlockedOverview = $derived(
    !vault.isAuthenticated && vault.identityPage === WorkspaceSection.Overview,
  )

  /** The current identity's card, which carries the "New vault" row. */
  const currentCardShown = $derived(
    cardsReady && showCards && projection.cards.some((card) => card.current),
  )
  /** Identity cards are on screen; they, not a flat vault list, carry
   * this browser's vaults. */
  const cardsShown = $derived(
    cardsReady && showCards && projection.cards.length > 0,
  )
  $effect(() => onCardsShown(cardsShown))
  const cardsListVaults = $derived(
    cardsReady &&
      projection.cards.some((card) =>
        card.vaults.some(
          (row) =>
            row.state === IdentityVaultRowState.Open ||
            row.state === IdentityVaultRowState.Available,
        ),
      ),
  )
</script>

<svelte:window onpopstate={syncVersions} />

{#snippet keyringActions(dismiss: () => void)}
  {@const alignment = displayed
    ? 'flex-col gap-1 px-1 py-2 text-xs @2xl:flex-row @2xl:gap-2 @2xl:text-sm'
    : 'justify-start gap-3 px-3 py-2 text-left'}
  <div
    class={[
      'grid w-full min-w-0 divide-border border border-border bg-background',
      displayed
        ? 'grid-cols-[1fr_1fr_1.28fr_auto] divide-x @md:grid-cols-[1fr_1fr_1fr_auto]'
        : 'max-w-[22rem] grid-cols-1 divide-y',
    ]}
    data-testid="keyring-actions"
  >
    <Button
      type="button"
      size="sm"
      variant="ghost"
      class="h-auto min-h-11 min-w-0 rounded-none whitespace-normal focus-visible:ring-inset focus-visible:ring-offset-0 {alignment}"
      data-testid="identity-new"
      aria-label={vault.t(I18N_KEYS.WorkspaceCreateIdentity)}
      title={vault.t(I18N_KEYS.WorkspaceNewIdentityDescription)}
      disabled={busy}
      onclick={() => {
        dismiss()
        onNewIdentity()
      }}
    >
      <Plus class="size-4" aria-hidden="true" />
      {vault.t(displayed ? I18N_KEYS.WorkspaceSwitchCreate : I18N_KEYS.WorkspaceCreateIdentity)}
    </Button>
    <Button
      type="button"
      size="sm"
      variant="ghost"
      class="h-auto min-h-11 min-w-0 rounded-none whitespace-normal focus-visible:ring-inset focus-visible:ring-offset-0 {alignment}"
      data-testid="identity-recover"
      aria-label={vault.t(I18N_KEYS.WorkspaceJoinIdentity)}
      title={vault.t(I18N_KEYS.WorkspaceRecoverIdentityDescription)}
      disabled={busy}
      onclick={() => {
        dismiss()
        onRecoverIdentity()
      }}
    >
      <LogIn class="size-4" aria-hidden="true" />
      {vault.t(displayed ? I18N_KEYS.WorkspaceSwitchJoin : I18N_KEYS.WorkspaceJoinIdentity)}
    </Button>
    <Button
      type="button"
      size="sm"
      variant="ghost"
      class="h-auto min-h-11 min-w-0 rounded-none whitespace-normal text-muted-foreground focus-visible:ring-inset focus-visible:ring-offset-0 {alignment}"
      data-testid="access-check-open-btn"
      aria-label={vault.t(I18N_KEYS.AccessCheckOpen)}
      disabled={busy}
      onclick={() => {
        dismiss()
        new VaultWorkspaceActions(vault).openAccessCheck()
      }}
    >
      <ShieldCheck class="size-4" aria-hidden="true" />
      <span class="min-w-0">{vault.t(displayed ? I18N_KEYS.WorkspaceSwitchCheck : I18N_KEYS.AccessCheckOpen)}</span>
    </Button>
    {#if displayed}{@render utilitiesMenu(KeyringUtilitiesLayout.ActionBar)}{/if}
  </div>
  {#if !displayed}{@render utilitiesMenu(KeyringUtilitiesLayout.Corner)}{/if}
{/snippet}

{#snippet utilitiesMenu(layout: KeyringUtilitiesLayout)}
  <KeyringUtilities {vault} {layout} active={versionsOpen}
    {...displayed && !ApplicationPath.current.releaseMount ? { onOpen: openVersions } : {}} />
{/snippet}

{#snippet unlockedIdentityOverview(storeId: string)}
  {#if currentHealth}
    {@const target: CloudSetupTarget = {
      storeId,
      location: WorkspaceLocation.overviewCloudSetup,
    }}
    <UnlockedIdentityOverview
      {vault}
      health={currentHealth}
      {onNewVault}
      {...storeId && onSetupCloud
        ? { onSetupCloud: () => onSetupCloud?.(target) }
        : {}}
    />
  {/if}
{/snippet}

<div
  class="grid min-w-0 grid-cols-1 gap-6"
  data-testid="identities-hub"
  aria-busy={busy}
>
  {#if !firstRun}
    <IdentitiesHero
      {vault}
      totals={projection.totals}
      showStats={cards.length > 0}
    />
  {/if}

  {@render children?.()}

  {#if unlockPanel && !unlockingIdentityId}
    <div
      class="nk-frame-sheet min-w-0 p-5 sm:p-6"
      data-testid="identity-unlock-standalone"
    >
      {@render unlockPanel()}
      {#if canAddVault && !currentCardShown}
        <div class="mt-5 border-t border-border pt-3">
          <button
            type="button"
            class="nk-vault-row nk-vault-row-add text-muted-foreground hover:text-foreground"
            data-testid="identity-new-vault"
            disabled={busy}
            onclick={onNewVault}
          >
            <span class="nk-vault-icon" aria-hidden="true">
              <Plus class="size-4" />
            </span>
            <span class="text-sm font-medium"
              >{vault.t(I18N_KEYS.WorkspaceNewVault)}</span
            >
          </button>
        </div>
      {/if}
    </div>
  {/if}

  {#if vaultPicker}
    {#if cardsShown}
      {#if cardsListVaults}
        <p
          class="nk-banner px-4 py-3 text-sm text-foreground"
          data-testid="login-choose-vault-hint"
          role="status"
        >
          {vault.t(I18N_KEYS.LoginChooseVaultHint)}
        </p>
      {/if}
    {:else}
      <div class="nk-frame-sheet min-w-0 p-5 sm:p-6">
        {@render vaultPicker()}
      </div>
    {/if}
  {/if}

  {#if showCards && !vaultPicker && strayVaults.length > 0}
    <div class="nk-frame-sheet min-w-0" data-testid="identity-stray-vaults">
      <ul class="p-2">
        {#each strayVaults as stray (stray.storeId)}
          <li>
            <button
              type="button"
              class="nk-vault-row"
              data-testid="identity-vault-row"
              data-store-id={stray.storeId}
              data-state="available"
              {...stray.storeId === selectedStoreId
                ? { 'aria-pressed': 'true' }
                : {}}
              disabled={busy}
              onclick={() => onOpenVault(stray.storeId)}
            >
              <span class="nk-vault-icon" aria-hidden="true">
                <FolderKey class="size-4" />
              </span>
              <span class="truncate text-[0.9375rem] font-medium">
                {stray.label || vault.t(I18N_KEYS.WorkspaceVaultFallback)}
              </span>
            </button>
          </li>
        {/each}
      </ul>
      {#if strayRecovery !== DeviceRecoveryKind.None}
        <div class="grid gap-3 px-4 pb-4" data-testid="identity-stray-recovery">
          {#if vault.errorMsg}
            <p class="text-sm text-pretty text-destructive" role="alert">
              {vault.errorMsg}
            </p>
          {/if}
          <DeviceRecoveryAction
            {vault}
            kind={strayRecovery}
            recoveryAppId={vault.deviceId}
          />
        </div>
      {/if}
    </div>
  {/if}

  {#if firstRun && vaultSetup}
    {#snippet utilities()}
      <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />
    {/snippet}
    <div>{@render vaultSetup(utilities)}</div>
  {:else if vaultSetup && setupHost.kind === VaultSetupHostKind.Draft}
    <div class="grid min-w-0 grid-cols-1">
      <IdentityDraftCard {vault}>
        {@render vaultSetup()}
      </IdentityDraftCard>
    </div>
  {/if}

  {#if showCards && !firstRun}
    {#if loader.state.kind === IdentityDirectoryLoadKind.Loading && vault.hasManager}
      <p
        class="flex items-center gap-2 text-sm text-muted-foreground"
        role="status"
      >
        <RefreshCw class="size-4 animate-spin" aria-hidden="true" />
        {vault.t(I18N_KEYS.DevicesAccessIdentityDirectoryLoading)}
      </p>
    {:else if loader.state.kind === IdentityDirectoryLoadKind.Failed}
      <p class="nk-banner px-4 py-3 text-sm text-muted-foreground" role="alert">
        {vault.t(I18N_KEYS.DevicesAccessIdentityDirectoryFailed)}
      </p>
      <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />
    {:else if loader.state.kind === IdentityDirectoryLoadKind.Ready}
      {#if !displayed}
        {@render keyringActions(() => {})}
      {/if}
      <section
        class="nk-identity-cards"
        aria-label={vault.t(I18N_KEYS.WorkspaceCardsLabel)}
        data-testid="identity-cards"
      >
        {#if displayed}
          {@const card = displayed}
          {#key card.identityId}
            {#snippet switcher()}
              <IdentitySwitcher
                {switcherId}
                {vault}
                {cards}
                selected={card}
                {busy}
                onChoose={chooseCard}
                actions={keyringActions}
              />
            {/snippet}
            {#snippet versionsPanel()}
              <SimpleReleasesPage panel={{ locale: vault.locale, close: closeVersions }} />
            {/snippet}
            <IdentityCard
              {...versionsOpen ? { versionsPanel } : {}}
              {switcher}
              {vault}
              {card}
              {selectedStoreId}
              {busy}
              canAddVault={(canAddVault ||
                (card.identityId === setupIdentityId && !setupShown)) &&
                card.current}
              {onOpenVault}
              onNewVault={card.identityId === setupIdentityId
                ? () => (setupOpen = true)
                : onNewVault}
              onUnlock={(identityId: string) => onUnlock(targetFor(identityId))}
              {onLock}
              {...card.current && currentHealth && onManageSection
                ? {
                    health: currentHealth,
                    onProtect: ({ action, storeId }: ProtectionSelection) => {
                      const step: ProtectionStepRequest = {
                        action,
                        vault,
                        openSection: (section: WorkspaceSection) => {
                          // A completed copy also offers Add another. Only the
                          // pending cloud step belongs to the setup guide.
                          if (
                            section === WorkspaceSection.Sync &&
                            action === currentHealth?.nextStep &&
                            storeId &&
                            onSetupCloud
                          ) {
                            const setup: CloudSetupTarget = {
                              storeId,
                              location: WorkspaceLocation.keyringCloudSetup,
                            }
                            return onSetupCloud(setup)
                          }
                          const target: IdentitySectionTarget = {
                            ...targetFor(card.identityId),
                            section,
                          }
                          onManageSection(target)
                        },
                      }
                      takeProtectionStep(step)
                    },
                  }
                : {}}
              overviewOpen={card.current && (overviewOpen || unlockedOverview)}
              {...overview && overviewOpen && card.current
                ? { overviewPanel: overview }
                : unlockedOverview && card.current
                  ? { overviewPanel: unlockedIdentityOverview }
                  : {}}
              {...onManageSection
                ? {
                    onManageSection: (section: WorkspaceSection) => {
                      const target: IdentitySectionTarget = {
                        ...targetFor(card.identityId),
                        section,
                      }
                      onManageSection(target)
                    },
                  }
                : {}}
              onUseIdentity={(identityId: string) =>
                onUseIdentity(targetFor(identityId))}
              {...onSelectVault ? { onSelectVault } : {}}
              {...onUnlockVault ? { onUnlockVault } : {}}
              {...onManageVault ? { onManageVault } : {}}
              onClosePanels={() => {
                clearVersions()
                setupOpen = false
                onClosePanels()
              }}
              {...accessPanel && card.current
                ? { unlockPanel: accessPanel }
                : vaultSetup &&
                    setupShown &&
                    card.identityId === setupIdentityId
                  ? { unlockPanel: vaultSetup }
                  : identityPrompt && card.current
                    ? { unlockPanel: identityPrompt, pinPromptOpen: true }
                    : unlockPanel && card.identityId === unlockingIdentityId
                      ? { unlockPanel }
                      : {}}
              {...vaultImport && card.current ? { vaultImport } : {}}
              {...vaultExtension ? { vaultExtension } : {}}
              {...requestPanel && card.current ? { requestPanel } : {}}
            />
          {/key}
        {/if}
      </section>
    {/if}
  {/if}
</div>
