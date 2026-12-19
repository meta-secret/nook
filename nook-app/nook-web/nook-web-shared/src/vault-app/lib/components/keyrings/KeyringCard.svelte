<!--
Key-tag card for one keyring: who it is (label, keys, session), what it
opens (its vaults), what still protects it from loss (a checklist row while
the unlocked keyring is at risk), and what you can do (lock, manage).
Opening a vault is the unlock: while locked, the selected vault's unlock
panel sits inside the card, which then spans the full row.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { Snippet } from 'svelte'
  import {
    CardPanel,
    ProtectionGuide,
    type KeyringCardPanel,
  } from './keyring-card-panel'
  import type { ProtectionSelection } from './protection-step'
  import KeyringProtectionToggle from './KeyringProtectionToggle.svelte'
  import KeyringProtectionGuide from './KeyringProtectionGuide.svelte'
  import LockedKeyringPanel from './LockedKeyringPanel.svelte'
  import { focusAfterRender } from '../login/focus-after-render'
  import VaultPanel from './VaultPanel.svelte'
  import KeyringCardHeader from './KeyringCardHeader.svelte'
  import {
    DeviceProtectionStatus,
    NookKeyringSetupState,
    type NookKeyringHealth,
    type NookKeyringNextStep,
  } from '$app-wasm'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import {
    ChevronRight,
    FolderKey,
    Lock,
    LayoutDashboard,
    LockOpen,
    Plus,
    RefreshCw,
    UserRoundCheck,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { CipherStrip } from '$lib/components/ui/cipher'
  import { StatusTag, StatusTone } from '$lib/components/ui/status-tag'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringCardStatus,
    KeyringVaultRowState,
    type KeyringCardView,
    type KeyringSectionTarget,
    type KeyringVaultRow,
  } from './keyring-card-model'

  let {
    vault,
    card,
    switcher,
    versionsPanel,
    selectedStoreId = '',
    busy = false,
    canAddVault = false,
    onOpenVault,
    onNewVault = () => {},
    onSelectVault,
    onClosePanels = () => {},
    onUnlockVault,
    onManageVault,
    onLock = () => {},
    onUnlock = () => {},
    onUseKeyring = () => {},
    health,
    onProtect,
    onManageSection,
    unlockPanel,
    overviewPanel,
    overviewOpen = false,
    vaultExtension,
    vaultImport,
    requestPanel,
    preview = false,
  }: {
    vault: VaultState
    card: KeyringCardView
    versionsPanel?: Snippet
    switcher?: Snippet
    selectedStoreId?: string
    busy?: boolean
    canAddVault?: boolean
    onOpenVault: (storeId: string) => void
    onNewVault?: () => void
    /** A vault row was opened beside the card: a locked browser selects
     * that vault. */
    onSelectVault?: (storeId: string) => void
    /** Close what the page opened beside the card (New vault, an import)
     * when another panel opens here. */
    onClosePanels?: () => void
    /** Unlock a vault from its panel and stay on the card; Open vault in
     * the panel then goes in. */
    onUnlockVault?: (storeId: string) => void
    /** One of a vault's own pages (its imports); a locked
     * vault unlocks first. */
    onManageVault?: (target: KeyringSectionTarget) => void
    onLock?: () => void
    /** Unlock the keyring with this device's passkey. */
    onUnlock?: (keyringId: string) => void | Promise<void>
    onUseKeyring?: (keyringId: string) => void
    /** How the unlocked keyring is protected against loss; until both
     * protections are done, the card offers its checklist. */
    health?: NookKeyringHealth
    /** Take the step that finishes an open protection task. */
    onProtect?: (selection: ProtectionSelection) => void
    /** Open one of the keyring's pages from Manage. Given, Manage on the
     * keyring this browser uses opens a menu of them. */
    onManageSection?: (section: WorkspaceSection) => void
    /** Setup panel (a new vault), shown beside the card's rows. */
    unlockPanel?: Snippet
    /** The keyring's overview, opened beside the card. */
    overviewPanel?: Snippet<[string]>
    /** The overview is open; Overview on the footer closes it. */
    overviewOpen?: boolean
    /** The browser extension for the open vault, in its panel. */
    vaultExtension?: Snippet
    vaultImport?: Snippet
    /** A request waiting on this keyring (a browser extension asking to
     * connect), beside the card when nothing else is open there. */
    requestPanel?: Snippet<[KeyringCardView]>
    /** A preview of a card that does not exist yet: no actions. */
    preview?: boolean
  } = $props()

  const live = $derived(card.status === KeyringCardStatus.Unlocked)
  /** Unlock the keyring alone. With a
   * vault's panel open beside the card, that vault then opens in place, as a
   * click on its row would, so the panel offers its actions. */
  async function unlockKeyring(): Promise<void> {
    await onUnlock(card.keyringId)
    const row = vaultOpenRow
    if (live && row?.state === KeyringVaultRowState.Available)
      onUnlockVault?.(row.storeId)
  }
  // Overview, Manage and New vault need the unlocked keyring: a locked
  // card keeps only its header and vaults.
  const managesHere = $derived(Boolean(onManageSection) && !preview && live)
  const resumesSetup = $derived(
    live && !preview && card.setupState === NookKeyringSetupState.Provisional,
  )
  const addsVault = $derived(canAddVault && live && !resumesSetup)

  function resumeSetup(): void {
    closeOthers()
    vault.openSection(WorkspaceSection.Setup)
    if (vault.workspaceSection === WorkspaceSection.Setup)
      vault.firstRun = FirstRunStage.Discover
  }
  /** The checklist opens only from its row. It never takes the place beside
   * the card by itself, so a landing leads with the vault, not with offers
   * setup has just made. */
  let guide = $state<ProtectionGuide>(ProtectionGuide.Closed)
  const toggleId = $props.id()
  // An opened checklist belongs to this unlock. The hub keys each card by
  // keyring.
  $effect(() => {
    if (!live || !card.current) {
      guide = ProtectionGuide.Closed
    }
  })
  /** The checklist row shows while the unlocked keyring has a step left,
   * and leaves once every row is done, the browser extension's included. */
  const protection = $derived(
    live &&
      card.current &&
      !preview &&
      !resumesSetup &&
      health &&
      onProtect &&
      !health.isComplete
      ? health
      : false,
  )

  function closeGuide(): void {
    guide = ProtectionGuide.Closed
    void focusAfterRender(toggleId)
  }

  /** One panel beside the card at a time: opening one closes the rest,
   * including what the page opened there (New vault, an import). */
  function closeOthers(): void {
    guide = ProtectionGuide.Closed
    vault.vaultPanelStoreId = ''
    if (overviewOpen) onManageSection?.(WorkspaceSection.Keyrings)
    onClosePanels()
  }

  function toggleOverview(): void {
    const opening = !overviewOpen
    closeOthers()
    if (opening) onManageSection?.(WorkspaceSection.Overview)
  }

  function toggleProtection(): void {
    const wasOpen = protectionOpen
    closeOthers()
    guide = wasOpen ? ProtectionGuide.Closed : ProtectionGuide.Open
  }

  const setupTargets = $derived.by(() => {
    const open = card.vaults.find(
      (row) => row.state === KeyringVaultRowState.Open,
    )
    if (open) return [open]
    // Another keyring's open vault does not hide import here: the
    // workspace switches to the chosen vault before it opens Import.
    return card.vaults.filter(
      (row) => row.state === KeyringVaultRowState.Available,
    )
  })
  /** Where imported secrets can go: the setup vaults, or else, on the
   * unlocked keyring, a vault only in the cloud, opened from there first. */
  const importTargets = $derived(
    setupTargets.length || !live
      ? setupTargets
      : card.vaults.filter(
          (row) => row.state === KeyringVaultRowState.Unavailable,
        ),
  )

  const setupStoreId = $derived(
    setupTargets.length === 1 && setupTargets[0] ? setupTargets[0].storeId : '',
  )

  function protect(action: NookKeyringNextStep): void {
    const selection: ProtectionSelection = {
      action,
      storeId: setupStoreId,
    }
    onProtect?.(selection)
  }

  async function importInto(row: KeyringVaultRow): Promise<void> {
    if (busy || !protectionOpen || !importTargets.includes(row)) return
    if (
      row.state === KeyringVaultRowState.Unavailable &&
      !(await openAwayVault(row.storeId))
    )
      return
    const target: KeyringSectionTarget = {
      keyringId: card.keyringId,
      storeId: row.storeId,
      section: WorkspaceSection.Import,
    }
    onManageVault?.(target)
  }

  function openNewVault(): void {
    closeOthers()
    onNewVault()
  }

  /** A vault opened beside the card from its row: how to get in, and
   * what belongs to that vault alone. Kept on the vault state, so the
   * panel stays open while the vault unlocks. */
  const vaultOpenId = $derived(vault.vaultPanelStoreId)
  // A vault not on this browser has no panel: picking it opens it, and the
  // panel shows once it is open.
  const vaultOpenRow = $derived(
    card.vaults.find(
      (row) =>
        row.storeId === vaultOpenId &&
        row.state !== KeyringVaultRowState.Unavailable,
    ),
  )
  // Page panels take priority over the opened checklist. Keep a selected vault
  // in vault state across unlock, even when a page temporarily covers it.
  const panel = $derived<KeyringCardPanel>(
    (versionsPanel && { kind: CardPanel.Versions, content: versionsPanel }) ||
    (unlockPanel && { kind: CardPanel.Unlock, content: unlockPanel }) ||
    (vaultOpenRow && { kind: CardPanel.Vault, row: vaultOpenRow }) ||
    (overviewPanel && { kind: CardPanel.Overview, content: overviewPanel }) ||
    (requestPanel && { kind: CardPanel.Request, content: requestPanel }) ||
    (overviewOpen && { kind: CardPanel.None }) ||
    (protection && guide === ProtectionGuide.Open && {
      kind: CardPanel.Protection,
      health: protection,
    }) ||
    (!preview &&
      card.current &&
      card.status === KeyringCardStatus.Locked &&
      vault.deviceProtectionStatus !== DeviceProtectionStatus.Error &&
      { kind: CardPanel.Locked }) ||
    { kind: CardPanel.None },
  )
  const protectionOpen = $derived(panel.kind === CardPanel.Protection)
  const spread = $derived(panel.kind !== CardPanel.None)

  function toggleVault(storeId: string): void {
    if (!versionsPanel && vaultOpenId === storeId) {
      vault.vaultPanelStoreId = ''
      return
    }
    closeOthers()
    vault.vaultPanelStoreId = storeId
    const row = card.vaults.find((candidate) => candidate.storeId === storeId)
    if (row?.state === KeyringVaultRowState.Unavailable) {
      // The unlocked keyring opens it from its sync provider right here:
      // the panel shows the open vault, with no second Open step.
      if (live) void openAwayVault(storeId)
      return
    }
    // An unlocked keyring opens its vault in place with no prompt, so the
    // panel offers the vault's own actions straight away.
    if (live && row?.state === KeyringVaultRowState.Available && onUnlockVault)
      onUnlockVault(storeId)
    else onSelectVault?.(storeId)
  }

  /** A vault this browser does not hold opens only on the unlocked
   * keyring, from its sync provider. */
  function rowDisabled(row: KeyringVaultRow): boolean {
    return busy || (row.state === KeyringVaultRowState.Unavailable && !live)
  }

  const rowPrefix = toggleId + '-vault-'

  function closeVault(storeId: string): void {
    vault.vaultPanelStoreId = ''
    void focusAfterRender(rowPrefix + storeId)
  }

  function revealPanel(panel: HTMLElement): void {
    const options: FocusOptions = { preventScroll: true }
    panel.focus(options)
    const box = panel.getBoundingClientRect()
    if (box.top >= 0 && box.bottom <= window.innerHeight) return
    const scrollOptions: ScrollIntoViewOptions = { block: 'start' }
    panel.scrollIntoView?.(scrollOptions)
  }

  /** A vault of the unlocked keyring this browser does not hold opens from
   * its sync provider, with the key the keyring granted this browser, in
   * place: the keyrings page stays, with the open vault's panel beside its
   * card. */
  async function openAwayVault(storeId: string): Promise<boolean> {
    // Settled before the open: once it opens, this page may give way to
    // the workspace, which keeps the keyrings page and this panel.
    vault.openSection(WorkspaceSection.Keyrings)
    vault.vaultPanelStoreId = storeId
    const opened = await vault.keyringControl.openVault(storeId)
    if (opened.isErr()) {
      vault.errorMsg = vault.t(opened.error.translationKey)
      vault.vaultPanelStoreId = ''
      return false
    }
    return true
  }
</script>

{#snippet panelRow(
  testId: string,
  title: string,
  hint: string,
  open: boolean,
  icon: Snippet,
  onclick: () => void,
)}
  <Button
    variant="vault-row"
    class="disabled:opacity-45"
    data-testid={testId}
    aria-expanded={open}
    {...open ? { 'aria-current': 'true' } : {}}
    disabled={busy}
    {onclick}
  >
    <span class="nk-vault-icon" aria-hidden="true">{@render icon()}</span>
    <span class="flex min-w-0 flex-1 flex-col">
      <span class="truncate text-[0.9375rem] font-medium">{title}</span>
      <span class="truncate text-xs text-muted-foreground">{hint}</span>
    </span>
    <ChevronRight
      class="size-4 flex-none text-muted-foreground"
      aria-hidden="true"
    />
  </Button>
{/snippet}

{#snippet overviewIcon()}<LayoutDashboard class="size-4" />{/snippet}
<!-- Large workspaces put details beside the active card. Narrow views stack them. -->
<article
  class="min-w-0 {spread
    ? 'col-span-full grid grid-cols-1 items-start gap-1.5 lg:contents'
    : 'flex flex-col'}"
  aria-label={card.label}
  data-testid="keyring-card"
  data-spread={spread ? 'true' : 'false'}
  data-keyring-id={card.keyringId}
  data-status={card.status}
  data-unlocking={unlockPanel ? 'true' : 'false'}
>
  {#if panel.kind === CardPanel.Vault}
    {@const row = panel.row}
    {#key row.storeId}
      <div
        class="nk-keyring-card-panel nk-frame-tab min-w-0 scroll-mt-18 p-5 sm:p-6 lg:px-7"
        tabindex="-1"
        role="group"
        aria-label={row.label || vault.t(I18N_KEYS.WorkspaceVaultFallback)}
        data-testid="keyring-card-vault"
        {@attach revealPanel}
      >
        {#if vaultImport && row.state === KeyringVaultRowState.Open}
          {@render vaultImport()}
        {:else}
          <VaultPanel
            {vault}
            {row}
            keyringName={card.label}
            unlockLabel={vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase
              ? I18N_KEYS.DeviceProtectionDevicePassphraseUnlock
              : I18N_KEYS.WorkspaceVaultPanelUnlockPasskey)}
            keyringOpen={live}
            {busy}
            {...vaultExtension ? { extension: vaultExtension } : {}}
            onOpen={() => onOpenVault(row.storeId)}
            onUnlock={() => onUnlockVault?.(row.storeId)}
            onUseKeyring={() => onUseKeyring(card.keyringId)}
            onManage={(section: WorkspaceSection) => {
              const target: KeyringSectionTarget = {
                keyringId: card.keyringId,
                storeId: row.storeId,
                section,
              }
              onManageVault?.(target)
            }}
            onClose={() => closeVault(row.storeId)}
          />
        {/if}
      </div>
    {/key}
  {:else if panel.kind === CardPanel.Protection}
    <div
      class="nk-keyring-card-panel nk-frame-tab min-w-0 scroll-mt-18 p-5 sm:p-6 lg:px-7"
      tabindex="-1"
      role="group"
      aria-label={vault.t(I18N_KEYS.IdentityProtectionRowTitle)}
      data-testid="keyring-card-protection"
      {@attach revealPanel}
    >
      <KeyringProtectionGuide
        {vault}
        {card}
        health={panel.health}
        {busy}
        canImport={Boolean(onManageVault)}
        {importTargets}
        onAction={protect}
        onImport={importInto}
        onClose={closeGuide}
      />
    </div>
  {/if}
  <div
    class="nk-keyring-card-frame nk-frame-keytag nk-frame-interactive flex min-w-0 flex-col {spread
      ? ''
      : 'flex-1'}"
    class:nk-frame-live={live}
  >
    <span class="nk-edge-glint" aria-hidden="true"></span>
    {#if !preview && (card.status === KeyringCardStatus.Locked || card.status === KeyringCardStatus.Elsewhere)}
      <!-- Locking folds what only an unlocked keyring offers back into the
           card: its header and vaults stay. -->
      <span
        class="nk-card-fold"
        aria-hidden="true"
        data-testid="keyring-card-fold"
      ></span>
    {/if}
    <KeyringCardHeader {vault} {card} {preview}>
      {@render switcher?.()}
    </KeyringCardHeader>

    {#if protection}
      <KeyringProtectionToggle
        {vault}
        health={protection}
        id={toggleId}
        open={protectionOpen}
        disabled={busy || Boolean(requestPanel)}
        onclick={toggleProtection}
      />
    {/if}

    <section
      class="flex-1 border-t border-border px-2 pb-2 pt-1"
      aria-label={card.label}
    >
      <div class="flex items-center justify-between px-2.5 pb-1 pt-2">
        <span class="nk-label">{vault.t(I18N_KEYS.WorkspaceCardVaults)}</span>
        <span class="nk-label">{card.vaults.length}</span>
      </div>
      <!-- Rows size to the card, not the window: beside an open panel the
           card is narrow, so the extension badge keeps only its icon and
           a long state truncates rather than pushing the name out. -->
      <ul class="@container">
        {#each card.vaults as row (row.storeId)}
          {@const selected =
            row.state !== KeyringVaultRowState.Open &&
            row.storeId === selectedStoreId}
          <li class="flex min-w-0 items-center">
            <Button
              variant="vault-row"
              class="min-w-0 flex-1"
              id={rowPrefix + row.storeId}
              data-testid="keyring-vault-row"
              data-store-id={row.storeId}
              data-state={row.state}
              {...row.state === KeyringVaultRowState.Open
                ? { 'aria-current': 'true' }
                : {}}
              {...selected ? { 'aria-pressed': 'true' } : {}}
              aria-expanded={!versionsPanel && vaultOpenId === row.storeId}
              {...row.state === KeyringVaultRowState.Available
                ? { title: vault.t(I18N_KEYS.WorkspaceVaultLockedHint) }
                : {}}
              disabled={rowDisabled(row)}
              onclick={() =>
                preview ? onOpenVault(row.storeId) : toggleVault(row.storeId)}
            >
              <span class="nk-vault-icon" aria-hidden="true">
                <FolderKey class="size-4" />
              </span>
              <span class="flex min-w-10 flex-col gap-1">
                <span class="truncate text-[0.9375rem] font-medium">
                  {row.label || vault.t(I18N_KEYS.WorkspaceVaultFallback)}
                </span>
              </span>
              {#if row.state === KeyringVaultRowState.Open}
                <span class="nk-lead" aria-hidden="true"></span>
                <StatusTag
                  tone={StatusTone.Success}
                  label={vault.t(I18N_KEYS.WorkspaceVaultOpen)}
                />
              {:else if row.state === KeyringVaultRowState.Available}
                <CipherStrip class="min-w-4 flex-1 px-2" length={48} />
                {#if selected}
                  <StatusTag
                    label={vault.t(I18N_KEYS.WorkspaceVaultSelected)}
                  />
                {:else}
                  <Lock
                    class="size-3.5 flex-none text-muted-foreground"
                    aria-hidden="true"
                  />
                {/if}
              {:else if row.state === KeyringVaultRowState.Dormant}
                <span class="min-w-4 flex-1" aria-hidden="true"></span>
                <span class="nk-tag min-w-0"
                  ><span class="truncate"
                    >{vault.t(I18N_KEYS.WorkspaceVaultDormant)}</span
                  ></span
                >
              {:else}
                <span class="min-w-4 flex-1" aria-hidden="true"></span>
                <span class="nk-tag min-w-0"
                  ><span class="truncate"
                    >{vault.t(I18N_KEYS.WorkspaceVaultUnavailable)}</span
                  ></span
                >
              {/if}
              {#if row.state === KeyringVaultRowState.Open || row.state === KeyringVaultRowState.Available}
                <ChevronRight
                  class="size-4 flex-none text-muted-foreground"
                  aria-hidden="true"
                />
              {/if}
            </Button>
          </li>
        {/each}
        {#if resumesSetup}
          <li>
            <Button
              variant="vault-row"
              class="nk-vault-row-add"
              data-testid="resume-keyring-setup"
              disabled={busy}
              onclick={resumeSetup}
            >
              <span class="nk-vault-icon" aria-hidden="true">
                <FolderKey class="size-4" />
              </span>
              <span class="text-sm font-medium"
                >{vault.t(I18N_KEYS.WorkspaceResumeSetup)}</span
              >
              <ChevronRight class="ml-auto size-4" aria-hidden="true" />
            </Button>
          </li>
        {:else if card.vaults.length === 0 && !addsVault}
          <li
            class="px-2.5 py-2.5 text-sm text-muted-foreground"
            data-testid="keyring-card-no-vaults"
          >
            {vault.t(I18N_KEYS.WorkspaceCardNoVaults)}
          </li>
        {/if}
        {#if addsVault}
          <li>
            <Button
              variant="vault-row"
              class="nk-vault-row-add font-medium text-foreground"
              data-testid="keyring-new-vault"
              disabled={busy}
              onclick={openNewVault}
            >
              <span class="nk-vault-icon" aria-hidden="true">
                <Plus class="size-4" />
              </span>
              <span class="text-sm font-medium"
                >{vault.t(I18N_KEYS.WorkspaceNewVault)}</span
              >
            </Button>
          </li>
        {/if}
      </ul>
    </section>

    {#if managesHere}
      <section
        class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-0.5 border-t border-border px-2 py-2"
      >
        {@render panelRow(
          'keyring-overview-toggle',
          vault.t(I18N_KEYS.IdentityOverviewEyebrow),
          vault.t(I18N_KEYS.IdentityOverviewRowHint),
          overviewOpen,
          overviewIcon,
          toggleOverview,
        )}
      </section>
    {/if}

    {#if !preview}
      <div class="nk-card-actions">
        {#if card.status === KeyringCardStatus.Locked && vault.deviceProtectionStatus === DeviceProtectionStatus.Error}
          <Button
            variant="plain"
            data-testid="keyring-protection-retry"
            disabled={busy}
            onclick={() => void vault.init()}
          >
            <RefreshCw
              class="size-4 text-muted-foreground"
              aria-hidden="true"
            />
            {vault.t(I18N_KEYS.DevicesAccessTryAgain)}
          </Button>
        {:else if card.status === KeyringCardStatus.Locked}
          <Button
            variant="plain"
            data-testid="keyring-unlock"
            id="keyring-unlock-action"
            title={vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey
              ? I18N_KEYS.WorkspaceUnlockIdentityTitle
              : I18N_KEYS.WorkspaceUnlock)}
            disabled={busy}
            onclick={() => void unlockKeyring()}
          >
            <LockOpen class="size-4 text-muted-foreground" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceUnlock)}
          </Button>
        {:else if live}
          <Button
            variant="plain"
            data-testid="keyring-lock"
            title={vault.t(I18N_KEYS.WorkspaceLockIdentityTitle)}
            disabled={busy}
            onclick={onLock}
          >
            <Lock class="size-4 text-muted-foreground" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceLock)}
          </Button>
        {:else if card.status === KeyringCardStatus.Inactive}
          <!-- A keyring not in use here makes it current, as its vaults'
               panels offer: it switches to its key stored on this browser. -->
          <Button
            variant="plain"
            data-testid="keyring-use"
            disabled={busy}
            onclick={() => onUseKeyring(card.keyringId)}
          >
            <UserRoundCheck
              class="size-4 text-muted-foreground"
              aria-hidden="true"
            />
            {vault.t(I18N_KEYS.WorkspaceUseIdentity)}
          </Button>
        {/if}
      </div>
    {/if}
  </div>
  {#if panel.kind === CardPanel.Versions}
    <div class="nk-keyring-card-panel nk-frame-tab min-w-0 p-3 sm:p-5">
      {@render panel.content()}
    </div>
  {:else if panel.kind === CardPanel.Unlock}
    <div
      class="nk-keyring-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="keyring-card-unlock"
    >
      {@render panel.content()}
    </div>
  {:else if panel.kind === CardPanel.Overview}
    <div
      class="nk-keyring-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="keyring-card-overview"
    >
      {@render panel.content(setupStoreId)}
    </div>
  {:else if panel.kind === CardPanel.Request}
    <div
      class="nk-keyring-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="keyring-card-request"
    >
      {@render panel.content(card)}
    </div>
  {:else if panel.kind === CardPanel.Locked}
    <LockedKeyringPanel {vault} />
  {/if}
</article>
