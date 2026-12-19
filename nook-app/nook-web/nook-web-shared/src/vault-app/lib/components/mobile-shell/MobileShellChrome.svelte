<script lang="ts">
  import { tick, untrack } from 'svelte'
  import type { Attachment } from 'svelte/attachments'
  import {
    ArrowRight,
    Check,
    ChevronRight,
    FolderPlus,
    Import,
    KeyRound,
    Lock,
    Plus,
    ShieldQuestion,
    ShieldAlert,
    Vault as VaultIcon,
  } from '@lucide/svelte'
  import { NookKeyringHealthStage, type NookKeyringHealth } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { Button } from '$lib/components/ui/button'
  import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
  import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'
  import LoginVaultNameForm from '$lib/components/login/LoginVaultNameForm.svelte'
  import { VaultNameHint } from '$lib/components/login/login-vault-name-form'
  import { KeyringCards } from '$lib/components/keyrings/keyring-cards.svelte'
  import { KeyringVaultRowState } from '$lib/components/keyrings/keyring-card-model'
  import MobileHeader from './MobileHeader.svelte'
  import MobilePageHeader from './MobilePageHeader.svelte'
  import MobileTabBar from './MobileTabBar.svelte'
  import MobileChoicePage from './MobileChoicePage.svelte'
  import MobileKeyringList from './MobileKeyringList.svelte'
  import { MobileShellPresence } from './mobile-shell-presence.svelte'
  import {
    MobileAttention,
    MobilePage,
    MobileSheet,
    MobileTab,
    type MobileAttentionSource,
    type MobilePlace,
    type MobileShell,
  } from './mobile-shell.svelte'

  let {
    vault,
    shell,
    place,
    health,
    keyringName,
    vaultName,
    pageTitle,
    backLabel,
    listEmpty,
    addLabel,
    addBlockedReason,
    onOpenTab,
    onBack,
    onLock,
    onAddSecret,
    onImport,
    onNewKeyring,
    onJoinKeyring,
    onManageVaults,
  }: {
    vault: VaultState
    shell: MobileShell
    place: MobilePlace
    /** Day-2 health of the keyring, assessed by nook-core. */
    health: NookKeyringHealth
    keyringName: string
    vaultName: string
    /** The title of a page pushed over a tab. */
    pageTitle: string
    backLabel: string
    /** The open vault's section is empty: its own empty state leads. */
    listEmpty: boolean
    addLabel: string
    /** Why adding is blocked; empty while it is allowed. */
    addBlockedReason: string
    onOpenTab: (tab: MobileTab) => void
    onBack: () => void
    onLock: () => void
    onAddSecret: () => void
    onImport: () => void
    onNewKeyring: () => void
    onJoinKeyring: () => void
    onManageVaults: () => void
  } = $props()

  const presence = MobileShellPresence.current()
  const present: Attachment<HTMLElement> = (element) => {
    if (presence) return presence.attach(element)
  }

  const keyringCards = new KeyringCards(untrack(() => vault))
  const cards = $derived(keyringCards.projection.cards)
  const busy = $derived(
    vault.isVerifying ||
      vault.isInitializing ||
      vault.isSaving ||
      vault.keyringTransitionPending,
  )
  /** The current keyring's vaults this browser can open, for the chips. */
  const vaultRows = $derived.by(() => {
    const current = cards.find((card) => card.current)
    if (!current) return []
    return current.vaults.filter(
      (row) =>
        row.state === KeyringVaultRowState.Open ||
        row.state === KeyringVaultRowState.Available,
    )
  })
  const canSwitchVault = $derived(vaultRows.some((row) => row.state === KeyringVaultRowState.Available))
  const attention = $derived.by(() => {
    const source: MobileAttentionSource = {
      stage: health.stage,
      keyCount: vault.keyringControl.memberCount(vault.vaultMembers.length),
      snapshot: vault.keyringControl.snapshot,
    }
    return new MobileAttention(source)
  })

  const root = $derived(place.page === MobilePage.Root)
  /** A secret's detail and adding a device bring their own Back. */
  const pushed = $derived(
    !root &&
      place.page !== MobilePage.SecretDetail &&
      place.page !== MobilePage.AddDevice,
  )
  const secretsHome = $derived(root && place.tab === MobileTab.Secrets)
  const localOnly = $derived(health.stage === NookKeyringHealthStage.LocalOnly)
  const chipsLabel = $derived.by(() => {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceMobileVaultChips,
      replacements: { name: keyringName },
    }
    return vault.t(request)
  })

  let previous = $state(MobileSheet.Closed)

  function newVault(): void {
    previous = shell.sheet
    shell.show(MobileSheet.NewVault)
  }

  async function closePage(): Promise<void> {
    const page = shell.sheet
    let trigger = 'mobile-keyring-switcher'
    if (page === MobileSheet.NewVault && previous !== MobileSheet.Closed) {
      trigger = previous === MobileSheet.Keyrings
        ? 'mobile-switcher-new-vault'
        : 'mobile-action-new-vault'
      shell.show(previous)
    } else {
      if (page === MobileSheet.VaultActions) trigger = 'mobile-vault-actions-btn'
      if (page === MobileSheet.NewVault) trigger = place.page === MobilePage.Vaults
        ? 'vault-admin-new-vault'
        : 'mobile-new-vault-chip'
      shell.close()
    }
    previous = MobileSheet.Closed
    await tick()
    document.querySelector<HTMLElement>(`[data-testid="${trigger}"]`)?.focus()
  }

  let nameForm = $state.raw<ReturnType<typeof LoginVaultNameForm>>()

  async function createVault(label: string): Promise<void> {
    // Back can leave the form while persistence is in progress. Only the
    // submitting form owns this navigation, even if New vault opens again.
    const submitting = nameForm
    await vault.createLocalVaultWithDeviceKeys(label)
    if (nameForm === submitting && !vault.errorMsg) {
      previous = MobileSheet.Closed
      shell.close()
    }
  }

  function openTab(tab: MobileTab): void {
    if (tab !== place.tab && vault.successMsg) vault.dismissSuccess()
    onOpenTab(tab)
  }

  function act(action: () => void): void {
    shell.close()
    action()
  }
</script>

<div class="contents" data-testid="mobile-shell" {@attach present}>
  {#if shell.sheet === MobileSheet.Closed}
    {#if root}
      <MobileHeader
        {vault}
        {vaultName}
        {canSwitchVault}
        onKeyrings={() => shell.show(MobileSheet.Keyrings)}
        {onLock}
        onVaultActions={() => shell.show(MobileSheet.VaultActions)}
      />
    {:else if pushed}
      <MobilePageHeader title={pageTitle} {backLabel} {onBack} />
    {/if}

    {@render status()}

    {#if secretsHome}
      {#if vaultRows.length > 1}
        <div
          class="flex gap-2 overflow-x-auto px-4 pt-3 [scrollbar-width:none]"
          role="group"
          aria-label={chipsLabel}
          data-testid="mobile-vault-chips"
        >
          {#each vaultRows as row (row.storeId)}
            {@const open = row.state === KeyringVaultRowState.Open}
            <Button
              variant="plain"
              class="nk-phone-chip gap-1.5"
              aria-pressed={open}
              data-testid="mobile-vault-chip"
              data-store-id={row.storeId}
              disabled={busy}
              onclick={() => {
                if (!open) void vault.switchToVault(row.storeId)
              }}
            >
              {#if !open}
                <Lock class="size-3.5 shrink-0" aria-hidden="true" />
                <span class="sr-only"
                  >{vault.t(I18N_KEYS.LoginUnlockVaultBtn)}</span
                >
              {/if}
              {row.label}
            </Button>
          {/each}
          <Button
            variant="plain"
            class="nk-phone-chip gap-1.5"
            data-testid="mobile-new-vault-chip"
            disabled={busy}
            onclick={newVault}
          >
            <Plus class="size-3.5" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceNewVault)}
          </Button>
        </div>
      {/if}
      {#if localOnly || !listEmpty}
        <div class={localOnly ? 'nk-phone-actions' : 'contents'}>
          {#if !listEmpty}
            <!-- The home's one lead: adding to the open vault. Import is the
                 smaller boxed alternative beside it. -->
            <div class="nk-phone-dock" data-testid="mobile-secrets-dock">
              <Button
                class="h-auto min-h-11 min-w-0 flex-1 px-2 whitespace-normal"
                data-testid="add-secret-btn"
                disabled={Boolean(addBlockedReason)}
                {...addBlockedReason ? { title: addBlockedReason } : {}}
                onclick={onAddSecret}
              >
                <Plus class="size-4" aria-hidden="true" />
                {addLabel}
              </Button>
              <Button
                size="sm"
                variant="outline"
                class="h-auto min-h-11 px-2 whitespace-normal"
                data-testid="mobile-import-btn"
                onclick={onImport}
              >
                <Import class="size-3.5" aria-hidden="true" />
                {vault.t(I18N_KEYS.WorkspaceMobileImport)}
              </Button>
            </div>
          {/if}
          {#if localOnly}
            <Button
              variant="plain"
              class="nk-phone-protection"
              data-testid="mobile-local-banner"
              onclick={() => openTab(MobileTab.Sync)}
            >
              <span class="nk-phone-protection-copy">
                <ShieldAlert class="row-span-2 size-6 self-center text-warning" aria-hidden="true" />
                <strong data-testid="mobile-local-title">
                  {vault.t(I18N_KEYS.WorkspaceMobileLocalTitle)}
                </strong>
                <span class="text-muted-foreground" data-testid="mobile-local-warning">
                  {vault.t(I18N_KEYS.WorkspaceMobileLocalWarning)}
                </span>
              </span>
              <span class="nk-phone-sync-link" data-testid="mobile-local-action">
                {vault.t(I18N_KEYS.WorkspaceMobileSetUpSync)}
                <ArrowRight class="size-4 shrink-0" aria-hidden="true" />
              </span>
            </Button>
          {/if}
        </div>
      {/if}
    {/if}

    {#if root}
      <MobileTabBar {vault} current={place.tab} {attention} onOpen={openTab} />
    {/if}
  {:else if shell.sheet === MobileSheet.Keyrings}
    <MobileChoicePage
      {backLabel}
      title={vault.t(canSwitchVault ? I18N_KEYS.WorkspaceMobileOpenVault : I18N_KEYS.SettingsMoreOptions)}
      testId="mobile-keyrings-sheet"
      onClose={closePage}
    >
      <div class="grid min-w-0 grid-cols-1">
        {#each canSwitchVault ? vaultRows : [] as row (row.storeId)}
          {@const open = row.state === KeyringVaultRowState.Open}
          <Button
            variant="plain"
            class="nk-phone-row min-w-0"
            data-testid="mobile-open-vault"
            data-store-id={row.storeId}
            aria-pressed={open}
            disabled={busy}
            onclick={() => {
              void closePage()
              if (!open) void vault.switchToVault(row.storeId)
            }}
          >
            <VaultIcon class="size-5 shrink-0" aria-hidden="true" />
            <span class="min-w-0 flex-1 truncate">{row.label}</span>
            {#if open}
              <Check class="size-4 shrink-0" aria-hidden="true" />
            {:else}
              <Lock class="size-4 shrink-0" aria-hidden="true" />
              <span class="sr-only">{vault.t(I18N_KEYS.LoginUnlockVaultBtn)}</span>
            {/if}
          </Button>
        {/each}
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-switcher-new-vault"
          disabled={busy}
          onclick={newVault}
        >
          <FolderPlus class="size-5 shrink-0" aria-hidden="true" />
          {vault.t(I18N_KEYS.WorkspaceNewVault)}
        </Button>
      </div>
      <details class="group min-w-0 border-t border-dotted">
        <summary
          class="flex min-h-12 cursor-pointer list-none items-center gap-3 font-[550] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
          data-testid="mobile-separate-keys"
        >
          <KeyRound size={18} aria-hidden="true" />
          <span class="flex-1">{vault.t(I18N_KEYS.WorkspaceMobileSeparateKeys)}</span>
          <ChevronRight size={16} class="group-open:rotate-90" aria-hidden="true" />
        </summary>
        <p class="mt-2 mb-3 text-sm text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.WorkspaceMobileSeparateHint)}
        </p>
        <MobileKeyringList
          {vault}
          {cards}
          onNewKeyring={() => act(onNewKeyring)}
          onJoinKeyring={() => act(onJoinKeyring)}
          onClose={closePage}
        />
      </details>
    </MobileChoicePage>
  {:else if shell.sheet === MobileSheet.VaultActions}
    <MobileChoicePage
      {backLabel}
      title={vault.t(I18N_KEYS.WorkspaceMobileVaultActions)}
      testId="mobile-vault-actions-sheet"
      onClose={closePage}
    >
      <div class="grid">
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-action-new-vault"
          disabled={busy}
          onclick={newVault}
        >
          <FolderPlus
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
          {vault.t(I18N_KEYS.WorkspaceNewVault)}
        </Button>
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-action-import"
          onclick={() => act(onImport)}
        >
          <Import
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
          {vault.t(I18N_KEYS.WorkspaceVaultPanelImport)}
        </Button>
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-action-vaults"
          onclick={() => act(onManageVaults)}
        >
          <VaultIcon
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
          {vault.t(I18N_KEYS.WorkspaceSectionVaults)}
        </Button>
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-action-access-check"
          onclick={() =>
            act(() => new VaultWorkspaceActions(vault).openAccessCheck())}
        >
          <ShieldQuestion
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
          {vault.t(I18N_KEYS.AccessCheckOpen)}
        </Button>
      </div>
    </MobileChoicePage>
  {:else if shell.sheet === MobileSheet.NewVault}
    <MobileChoicePage
      {backLabel}
      title={vault.t(I18N_KEYS.WorkspaceNewVault)}
      testId="mobile-new-vault-sheet"
      onClose={closePage}
    >
      {@render status()}
      <p class="text-sm text-pretty text-muted-foreground">
        {vault.t(I18N_KEYS.LoginNewVaultDescriptionCreate)}
      </p>
      <LoginVaultNameForm
        bind:this={nameForm}
        {vault}
        isVerifying={vault.isVerifying}
        isInitializing={vault.isInitializing}
        testId="login-create-additional-vault-btn"
        hint={VaultNameHint.Hidden}
        submitLabel={vault.t(I18N_KEYS.LoginVaultPickerCreateNew)}
        onCreate={createVault}
      />
    </MobileChoicePage>
  {/if}
</div>

{#snippet status()}
  <VaultStatusBar
    {vault}
    lastSync={vault.lastSync}
    successMsg={vault.successMsg}
    errorMsg={vault.errorMsg}
    showSyncStatus={false}
    showStorageIcon={false}
    variant={VaultStatusBarVariant.Toast}
    onDismissSuccess={() => vault.dismissSuccess()}
    onDismissError={() => vault.dismissError()}
  />
{/snippet}
