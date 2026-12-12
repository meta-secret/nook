<!--
Key-tag card for one identity: who it is (label, keys, session), what it
opens (its vaults), what still protects it from loss (a checklist row while
the unlocked identity is at risk), and what you can do (lock, manage).
Opening a vault is the unlock: while locked, the selected vault's unlock
panel sits inside the card, which then spans the full row.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { VaultCountMessage, vault_count_message_key } from "$app-wasm";
  import type { Snippet } from 'svelte'
  import {
    offersBrowserExtension,
    type ProtectionSelection,
  } from './protection-step'
  import IdentityProtectionPanel from './IdentityProtectionPanel.svelte'
  import {
    localizeProviderLabel,
    localizedProviderStorageDetail,
  } from '$lib/auth/providers'
  import LockedIdentityPanel from './LockedIdentityPanel.svelte'
  import { focusAfterRender } from '../login/focus-after-render'
  import VaultPanel from './VaultPanel.svelte'
  import VaultActivityStatus from './VaultActivityStatus.svelte'
  import {
    DeviceProtectionStatus,
    NookIdentitySetupState,
    NookIdentityNudge,
    type NookIdentityHealth,
    type NookIdentityNextStep,
  } from '$app-wasm'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import {
    Asterisk,
    ChevronRight,
    Fingerprint,
    FolderKey,
    Lock,
    LayoutDashboard,
    LockOpen,
    Plus,
    RefreshCw,
    ShieldAlert,
    UserRoundCheck,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { CipherStrip } from '$lib/components/ui/cipher'
  import {
    StatusMark,
    StatusTag,
    StatusTone,
  } from '$lib/components/ui/status-tag'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityCardStatus,
    IdentityKeyKind,
    IdentityVaultRowState,
    type IdentityCardView,
    type IdentitySectionTarget,
    type IdentityVaultRow,
  } from './identity-card-model'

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
    onUseIdentity = () => {},
    health,
    onProtect,
    onManageSection,
    unlockPanel,
    pinPromptOpen = false,
    overviewPanel,
    overviewOpen = false,
    vaultExtension,
    vaultImport,
    requestPanel,
    preview = false,
  }: {
    vault: VaultState
    card: IdentityCardView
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
    onManageVault?: (target: IdentitySectionTarget) => void
    onLock?: () => void
    /** Unlock the identity with this device's passkey. */
    onUnlock?: (identityId: string) => void | Promise<void>
    onUseIdentity?: (identityId: string) => void
    /** How the unlocked identity is protected against loss; until both
     * protections are done, the card offers its checklist. */
    health?: NookIdentityHealth
    /** Take the step that finishes an open protection task. */
    onProtect?: (selection: ProtectionSelection) => void
    /** Open one of the identity's pages from Manage. Given, Manage on the
     * identity this browser uses opens a menu of them. */
    onManageSection?: (section: WorkspaceSection) => void
    /** Setup panel (a new vault), shown beside the card's rows. */
    unlockPanel?: Snippet
    pinPromptOpen?: boolean
    /** The identity's overview, opened beside the card. */
    overviewPanel?: Snippet<[string]>
    /** The overview is open; Overview on the footer closes it. */
    overviewOpen?: boolean
    /** The browser extension for the open vault, in its panel. */
    vaultExtension?: Snippet
    vaultImport?: Snippet
    /** A request waiting on this identity (a browser extension asking to
     * connect), beside the card when nothing else is open there. */
    requestPanel?: Snippet<[IdentityCardView]>
    /** A preview of a card that does not exist yet: no actions. */
    preview?: boolean
  } = $props()

  const live = $derived(card.status === IdentityCardStatus.Unlocked)
  /** Where the open keyring syncs, named on its done sync step. */
  const syncSummary = $derived(
    live
      ? vault.identityControl.mounts
          .map((mount) => {
            const title: Parameters<typeof localizeProviderLabel>[0] = {
              label: mount.label,
              t: vault.t,
            }
            const detail: Parameters<typeof localizedProviderStorageDetail>[0] =
              { provider: mount, t: vault.t }
            return [
              localizeProviderLabel(title),
              localizedProviderStorageDetail(detail),
            ]
              .filter(Boolean)
              .join(' · ')
          })
          .join(', ')
      : '',
  )
  /** Unlock the identity alone. With a
   * vault's panel open beside the card, that vault then opens in place, as a
   * click on its row would, so the panel offers its actions. */
  async function unlockIdentity(): Promise<void> {
    await onUnlock(card.identityId)
    const row = vaultOpenRow
    if (live && row?.state === IdentityVaultRowState.Available)
      onUnlockVault?.(row.storeId)
  }
  // Overview, Manage and New vault need the unlocked identity: a locked
  // card keeps only its header and vaults.
  const managesHere = $derived(Boolean(onManageSection) && !preview && live)
  const resumesSetup = $derived(
    live && !preview && card.setupState === NookIdentitySetupState.Provisional,
  )
  const addsVault = $derived(canAddVault && live && !resumesSetup)

  function resumeSetup(): void {
    closeOthers()
    vault.openSection(WorkspaceSection.Setup)
    if (vault.workspaceSection === WorkspaceSection.Setup)
      vault.firstRun = FirstRunStage.Discover
  }
  let guideDismissed = $state(false)
  let choosingImport = $state(false)
  const chooserId = $props.id()
  // A dismissal belongs to this unlock. The hub keys each card by identity.
  $effect(() => {
    if (!live || !card.current) {
      guideDismissed = false
      choosingImport = false
    }
  })
  /** The checklist row shows while the unlocked identity has a step left,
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
  const protectionProgress = $derived.by(() => {
    if (protection === false) return ''
    const progress = protection.progress
    const progressRequest: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.IdentityProtectionRowProgress,
      replacements: {
        done: String(progress.done),
        total: String(progress.total),
      },
    }
    return vault.t(progressRequest)
  })
  /** What finishing setup gives: autologin only when the extension is offered. */
  const protectionBenefit = $derived(
    protection === false
      ? ''
      : vault.t(
          offersBrowserExtension(protection)
            ? I18N_KEYS.IdentityProtectionRowBenefitExtension
            : I18N_KEYS.IdentityProtectionRowBenefit,
        ),
  )

  function dismissGuide(): void {
    guideDismissed = true
    choosingImport = false
  }

  function closeGuide(): void {
    dismissGuide()
    void focusAfterRender(`${chooserId}-toggle`)
  }

  /** One panel beside the card at a time: opening one closes the rest,
   * including what the page opened there (New vault, an import). */
  function closeOthers(): void {
    if (live) dismissGuide()
    vault.vaultPanelStoreId = ''
    if (overviewOpen) onManageSection?.(WorkspaceSection.Identities)
    onClosePanels()
  }

  function toggleOverview(): void {
    const opening = !overviewOpen
    closeOthers()
    if (opening) onManageSection?.(WorkspaceSection.Overview)
  }

  function toggleProtection(): void {
    const opening = !protectionOpen
    closeOthers()
    guideDismissed = !opening
  }

  const setupTargets = $derived.by(() => {
    const open = card.vaults.find(
      (row) => row.state === IdentityVaultRowState.Open,
    )
    if (open) return [open]
    // Another keyring's open vault does not hide import here: the
    // workspace switches to the chosen vault before it opens Import.
    return card.vaults.filter(
      (row) => row.state === IdentityVaultRowState.Available,
    )
  })
  /** Where imported secrets can go: the setup vaults, or else, on the
   * unlocked keyring, a vault only in the cloud, opened from there first. */
  const importTargets = $derived(
    setupTargets.length || !live
      ? setupTargets
      : card.vaults.filter(
          (row) => row.state === IdentityVaultRowState.Unavailable,
        ),
  )

  const setupStoreId = $derived(
    setupTargets.length === 1 && setupTargets[0] ? setupTargets[0].storeId : '',
  )

  function protect(action: NookIdentityNextStep): void {
    const selection: ProtectionSelection = {
      action,
      storeId: setupStoreId,
    }
    onProtect?.(selection)
  }

  function importLabel(row: IdentityVaultRow): string {
    const name = row.label.trim() || vault.t(I18N_KEYS.LoginVaultPickerUnnamed)
    const duplicate = card.vaults.some(
      (other) =>
        other.storeId !== row.storeId &&
        other.label.trim() === row.label.trim(),
    )
    return duplicate ? `${name} · ${row.storeId}` : name
  }

  async function importInto(row: IdentityVaultRow): Promise<void> {
    if (busy || !protectionOpen || !importTargets.includes(row)) return
    choosingImport = false
    if (
      row.state === IdentityVaultRowState.Unavailable &&
      !(await openAwayVault(row.storeId))
    )
      return
    const target: IdentitySectionTarget = {
      identityId: card.identityId,
      storeId: row.storeId,
      section: WorkspaceSection.Import,
    }
    onManageVault?.(target)
  }

  function beginImport(): void {
    const first = importTargets[0]
    if (!first || busy) return
    if (importTargets.length === 1) return void importInto(first)
    choosingImport = !choosingImport
    if (choosingImport) void focusAfterRender(chooserId)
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
        row.state !== IdentityVaultRowState.Unavailable,
    ),
  )
  const idle = $derived(
    !versionsPanel &&
    !unlockPanel &&
      !overviewOpen &&
      !overviewPanel &&
      !requestPanel &&
      !vaultOpenRow,
  )
  const protectionOpen = $derived(Boolean(protection) && !guideDismissed && idle)
  const lockedOpen = $derived(
    idle &&
      !preview &&
      card.current &&
      card.status === IdentityCardStatus.Locked &&
      vault.deviceProtectionStatus !== DeviceProtectionStatus.Error,
  )
  /** A panel beside the card: the card spreads across its whole row. */
  const spread = $derived(
    Boolean(
      versionsPanel ||
      lockedOpen ||
      unlockPanel ||
      overviewPanel ||
      requestPanel ||
      (protection && protectionOpen) ||
      vaultOpenRow,
    ),
  )

  function toggleVault(storeId: string): void {
    if (!versionsPanel && vaultOpenId === storeId) {
      vault.vaultPanelStoreId = ''
      return
    }
    closeOthers()
    vault.vaultPanelStoreId = storeId
    const row = card.vaults.find((candidate) => candidate.storeId === storeId)
    if (row?.state === IdentityVaultRowState.Unavailable) {
      // The unlocked keyring opens it from its sync provider right here:
      // the panel shows the open vault, with no second Open step.
      if (live) void openAwayVault(storeId)
      return
    }
    // An unlocked identity opens its vault in place with no prompt, so the
    // panel offers the vault's own actions straight away.
    if (live && row?.state === IdentityVaultRowState.Available && onUnlockVault)
      onUnlockVault(storeId)
    else onSelectVault?.(storeId)
  }

  const kindKey = $derived(
    card.keyKind === IdentityKeyKind.Passkey
      ? I18N_KEYS.WorkspaceKeyKindPasskey
      : card.keyKind === IdentityKeyKind.Pin
        ? I18N_KEYS.WorkspaceKeyKindPin
        : card.keyKind === IdentityKeyKind.Mixed
          ? I18N_KEYS.WorkspaceKeyKindMixed
          : I18N_KEYS.WorkspaceKeyKindNone,
  )
  const keysLine = $derived.by(() => {
    const countRequest: Parameters<typeof vault.t>[0] = {
      key: vault_count_message_key(VaultCountMessage.KeyringKeys, card.keyCount),
      replacements: { count: String(card.keyCount) },
    }
    const summary: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceKeyKindSummary,
      replacements: { kind: vault.t(kindKey), quantity: vault.t(countRequest) },
    }
    return vault.t(summary)
  })

  const statusLabel = $derived.by(() => {
    switch (card.status) {
      case IdentityCardStatus.Unlocked:
        return vault.t(I18N_KEYS.WorkspaceStatusUnlocked)
      case IdentityCardStatus.Locked:
        return vault.t(I18N_KEYS.WorkspaceStatusLocked)
      case IdentityCardStatus.Inactive:
        return vault.t(I18N_KEYS.WorkspaceStatusInactive)
      case IdentityCardStatus.Elsewhere:
        return vault.t(I18N_KEYS.WorkspaceStatusElsewhere)
    }
  })

  /** A vault this browser does not hold opens only on the unlocked
   * identity, from its sync provider. */
  function rowDisabled(row: IdentityVaultRow): boolean {
    return busy || (row.state === IdentityVaultRowState.Unavailable && !live)
  }

  /** A vault of the unlocked identity this browser does not hold opens from
   * its sync provider, with the key the identity granted this browser, in
   * place: the keyrings page stays, with the open vault's panel beside its
   * card. */
  async function openAwayVault(storeId: string): Promise<boolean> {
    // Settled before the open: once it opens, this page may give way to
    // the workspace, which keeps the keyrings page and this panel.
    vault.openSection(WorkspaceSection.Identities)
    vault.vaultPanelStoreId = storeId
    const opened = await vault.identityControl.openVault(storeId)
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
{#snippet unlockedStatus()}
  <StatusTag
    tone={StatusTone.Success}
    label={statusLabel}
    title={vault.t(I18N_KEYS.WorkspaceStatusUnlockedTitle)}
    testId="identity-card-status"
  />
{/snippet}

<!-- Large workspaces put details beside the active card. Narrow views stack them. -->
<article
  class="min-w-0 {spread
    ? 'col-span-full grid grid-cols-1 items-start gap-1.5 lg:contents'
    : 'flex flex-col'}"
  aria-label={card.label}
  data-testid="identity-card"
  data-spread={spread ? 'true' : 'false'}
  data-identity-id={card.identityId}
  data-status={card.status}
  data-unlocking={unlockPanel ? 'true' : 'false'}
>
  <div
    class="nk-identity-card-frame nk-frame-keytag nk-frame-interactive flex min-w-0 flex-col {spread
      ? ''
      : 'flex-1'}"
    class:nk-frame-live={live}
  >
    <span class="nk-edge-glint" aria-hidden="true"></span>
    {#if !preview && (card.status === IdentityCardStatus.Locked || card.status === IdentityCardStatus.Elsewhere)}
      <!-- Locking folds what only an unlocked identity offers back into the
           card: its header and vaults stay. -->
      <span
        class="nk-card-fold"
        aria-hidden="true"
        data-testid="identity-card-fold"
      ></span>
    {/if}
    <!-- Name and state on one line; the badge says how the identity unlocks
         (its key count in its title), and its ID, three words, tells keyrings
         apart: every device of a keyring shows the same ones. -->
    <header
      class="@container relative flex flex-wrap items-center gap-3 px-4 py-3.5 sm:px-5"
    >
      <span class="relative inline-flex flex-none" title={keysLine}>
        <span class="nk-monogram" aria-hidden="true">
          {card.monogram}
        </span>
        <span class="nk-key-badge" aria-hidden="true">
          {#if card.keyKind === IdentityKeyKind.Pin}
            <Asterisk class="size-3" />
          {:else}
            <Fingerprint class="size-3" />
          {/if}
        </span>
      </span>
      <div class="min-w-0 flex-1 pr-1">
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <h3
            class="min-w-0 truncate text-base font-semibold tracking-tight text-foreground"
            data-testid="identity-card-label"
          >
            {card.label || vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
          </h3>
          <span class="sr-only" data-testid="identity-card-keys"
            >{keysLine}</span
          >
          <span class="flex flex-none items-center">
            {#if live && !preview}
              <VaultActivityStatus {vault} idle={unlockedStatus} />
            {:else if live}
              {@render unlockedStatus()}
            {:else}
              <StatusTag
                mark={StatusMark.Icon}
                label={statusLabel}
                testId="identity-card-status"
              >
                {#snippet icon()}
                  <Lock class="size-3" aria-hidden="true" />
                {/snippet}
              </StatusTag>
            {/if}
          </span>
        </div>
        {#if card.fingerprint.length > 0}
          <p
            class="nk-fingerprint mt-1 flex items-center gap-1.5"
            title={vault.t(I18N_KEYS.WorkspaceFingerprintTitle)}
            data-testid="identity-card-words"
          >
            <span class="nk-fingerprint-label"
              >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}</span
            >
            <span class="truncate">{card.fingerprint.join('-')}</span>
          </p>
        {/if}
      </div>
      {@render switcher?.()}
    </header>

    {#if protection}
      <section class="border-t border-border px-2 py-2">
        <Button
          variant="vault-row"
          class={protection.nudge === NookIdentityNudge.Urge
            ? 'bg-destructive/5'
            : 'setup-row'}
          id={`${chooserId}-toggle`}
          data-testid="identity-protection-toggle"
          data-nudge={protection.nudge === NookIdentityNudge.Urge
            ? 'urge'
            : protection.nudge === NookIdentityNudge.Suggest
              ? 'suggest'
              : 'quiet'}
          aria-expanded={protectionOpen}
          {...protectionOpen ? { 'aria-current': 'true' } : {}}
          disabled={busy || Boolean(requestPanel)}
          onclick={toggleProtection}
        >
          <!-- Orange while a protection is missing; red once many items
               live only in this browser. -->
          <span
            class="nk-vault-icon {protection.nudge === NookIdentityNudge.Urge
              ? 'border-destructive/40 text-destructive'
              : 'setup-shield'}"
            aria-hidden="true"
          >
            <ShieldAlert class="size-4" />
          </span>
          <span class="flex min-w-0 flex-1 flex-col">
            <span
              class="wrap-anywhere whitespace-normal text-[0.9375rem] font-medium"
              >{vault.t(I18N_KEYS.IdentityProtectionRowTitle)}</span
            >
            <span
              class="wrap-anywhere whitespace-normal text-xs {protection.nudge ===
              NookIdentityNudge.Urge
                ? 'text-destructive'
                : 'setup-progress'}"
              data-testid="identity-protection-row-detail"
              >{protectionProgress} <span aria-hidden="true">·</span>
              {protectionBenefit}</span
            >
          </span>
          <ChevronRight
            class="size-4 flex-none text-muted-foreground"
            aria-hidden="true"
          />
        </Button>
      </section>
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
            row.state !== IdentityVaultRowState.Open &&
            row.storeId === selectedStoreId}
          <li class="flex min-w-0 items-center">
            <Button
              variant="vault-row"
              class="min-w-0 flex-1"
              data-testid="identity-vault-row"
              data-store-id={row.storeId}
              data-state={row.state}
              {...row.state === IdentityVaultRowState.Open
                ? { 'aria-current': 'true' }
                : {}}
              {...selected ? { 'aria-pressed': 'true' } : {}}
              aria-expanded={!versionsPanel && vaultOpenId === row.storeId}
              {...row.state === IdentityVaultRowState.Available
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
              {#if row.state === IdentityVaultRowState.Open}
                <span class="nk-lead" aria-hidden="true"></span>
                <StatusTag
                  tone={StatusTone.Success}
                  label={vault.t(I18N_KEYS.WorkspaceVaultOpen)}
                />
              {:else if row.state === IdentityVaultRowState.Available}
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
              {:else if row.state === IdentityVaultRowState.Dormant}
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
              {#if row.state === IdentityVaultRowState.Open || row.state === IdentityVaultRowState.Available}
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
            data-testid="identity-card-no-vaults"
          >
            {vault.t(I18N_KEYS.WorkspaceCardNoVaults)}
          </li>
        {/if}
        {#if addsVault}
          <li>
            <Button
              variant="vault-row"
              class="nk-vault-row-add font-medium text-foreground"
              data-testid="identity-new-vault"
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
          'identity-overview-toggle',
          vault.t(I18N_KEYS.IdentityOverviewEyebrow),
          vault.t(I18N_KEYS.IdentityOverviewRowHint),
          overviewOpen,
          overviewIcon,
          toggleOverview,
        )}
      </section>
    {/if}

    {#if !preview && !pinPromptOpen}
      <div class="nk-card-actions">
        {#if card.status === IdentityCardStatus.Locked && vault.deviceProtectionStatus === DeviceProtectionStatus.Error}
          <Button
            variant="plain"
            data-testid="identity-protection-retry"
            disabled={busy}
            onclick={() => void vault.init()}
          >
            <RefreshCw
              class="size-4 text-muted-foreground"
              aria-hidden="true"
            />
            {vault.t(I18N_KEYS.DevicesAccessTryAgain)}
          </Button>
        {:else if card.status === IdentityCardStatus.Locked}
          <Button
            variant="plain"
            data-testid="identity-unlock"
            id="identity-unlock-action"
            title={vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey
              ? I18N_KEYS.WorkspaceUnlockIdentityTitle
              : I18N_KEYS.WorkspaceUnlock)}
            disabled={busy}
            onclick={() => void unlockIdentity()}
          >
            <LockOpen class="size-4 text-muted-foreground" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceUnlock)}
          </Button>
        {:else if live}
          <Button
            variant="plain"
            data-testid="identity-lock"
            title={vault.t(I18N_KEYS.WorkspaceLockIdentityTitle)}
            disabled={busy}
            onclick={onLock}
          >
            <Lock class="size-4 text-muted-foreground" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceLock)}
          </Button>
        {:else if card.status === IdentityCardStatus.Inactive}
          <!-- An identity not in use here makes it current, as its vaults'
               panels offer: it switches to its key stored on this browser. -->
          <Button
            variant="plain"
            data-testid="identity-use"
            disabled={busy}
            onclick={() => onUseIdentity(card.identityId)}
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
  {#if versionsPanel}
    <div class="nk-identity-card-panel nk-frame-tab min-w-0 p-3 sm:p-5">
      {@render versionsPanel()}
    </div>
  {:else if unlockPanel}
    <div
      class="nk-identity-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="identity-card-unlock"
    >
      {@render unlockPanel()}
    </div>
  {:else if vaultOpenRow}
    <div
      class="nk-identity-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="identity-card-vault"
    >
      {#if vaultImport && vaultOpenRow.state === IdentityVaultRowState.Open}
        {@render vaultImport()}
      {:else}
        <VaultPanel
          {vault}
          row={vaultOpenRow}
          identityName={card.label}
          unlockLabel={card.keyKind === IdentityKeyKind.Pin
            ? vault.t(I18N_KEYS.WorkspaceVaultPanelUnlockPin)
            : vault.t(I18N_KEYS.WorkspaceVaultPanelUnlockPasskey)}
          identityOpen={live}
          {busy}
          {...vaultExtension ? { extension: vaultExtension } : {}}
          onOpen={() => onOpenVault(vaultOpenRow.storeId)}
          onUnlock={() => onUnlockVault?.(vaultOpenRow.storeId)}
          onUseIdentity={() => onUseIdentity(card.identityId)}
          onManage={(section: WorkspaceSection) => {
            const target: IdentitySectionTarget = {
              identityId: card.identityId,
              storeId: vaultOpenRow.storeId,
              section,
            }
            onManageVault?.(target)
          }}
          onClose={() => (vault.vaultPanelStoreId = '')}
        />
      {/if}
    </div>
  {:else if protection && protectionOpen}
    <div
      class="nk-identity-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="identity-card-protection"
    >
      <IdentityProtectionPanel
        {vault}
        health={protection}
        identityName={card.label ||
          vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
        {busy}
        {syncSummary}
        onAction={protect}
        onClose={closeGuide}
        {...onManageVault && importTargets.length
          ? { onImport: beginImport }
          : {}}
        {...importTargets.length === 1 && importTargets[0]
          ? { importVaultName: importLabel(importTargets[0]) }
          : {}}
        {...importTargets.length > 1
          ? { importChooser: { id: chooserId, expanded: choosingImport } }
          : {}}
      />
      {#if choosingImport && importTargets.length > 1}
        <div
          id={chooserId}
          tabindex="-1"
          class="mt-3 grid min-w-0 gap-2"
          role="group"
          aria-labelledby={`${chooserId}-heading`}
        >
          <h3 id={`${chooserId}-heading`} class="text-sm font-medium">
            {vault.t(I18N_KEYS.ReceiverChooseVault)}
          </h3>
          {#each importTargets as row (row.storeId)}
            <Button
              variant="vault-row"
              data-testid="identity-import-target"
              data-store-id={row.storeId}
              class="min-w-0 text-start"
              disabled={busy}
              onclick={() => void importInto(row)}
            >
              <FolderKey class="size-4 shrink-0" aria-hidden="true" />
              <span class="min-w-0 flex-1 wrap-anywhere">
                {importLabel(row)}
              </span>
              <ChevronRight class="size-4 shrink-0" aria-hidden="true" />
            </Button>
          {/each}
        </div>
      {/if}
    </div>
  {:else if overviewPanel}
    <div
      class="nk-identity-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="identity-card-overview"
    >
      {@render overviewPanel(setupStoreId)}
    </div>
  {:else if requestPanel}
    <div
      class="nk-identity-card-panel nk-frame-tab min-w-0 p-5 sm:p-6 lg:px-7"
      data-testid="identity-card-request"
    >
      {@render requestPanel(card)}
    </div>
  {:else if lockedOpen}
    <LockedIdentityPanel {vault} />
  {/if}
</article>

<style>
  section > :global(.setup-row) {
    --setup-orange: #e75f00;
    --setup-progress: #ad4100;
    background: color-mix(in srgb, var(--setup-orange) 6%, var(--card));
  }
  :global(.dark) section > :global(.setup-row) {
    --setup-orange: #ff7800;
    --setup-progress: #ff9c48;
  }
  section > :global(.setup-row[aria-expanded='true']),
  section > :global(.setup-row:hover:enabled) {
    background: color-mix(in srgb, var(--setup-orange) 12%, var(--card));
  }
  section > :global(.setup-row[aria-expanded='true']) {
    box-shadow: inset 2px 0 var(--setup-orange);
  }
  .setup-shield {
    color: var(--setup-orange);
  }
  .setup-progress {
    color: var(--setup-progress);
  }
</style>
