<!--
One vault, opened beside its keyring's card from the vault's row. Locked,
it unlocks with this device's passkey. Open, it offers to go in.
Below, what belongs to this vault alone (its name, imports, the browser
extension), usable once it is open.
-->
<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import type { Snippet } from 'svelte'
  import {
    ArrowRight,
    ChevronRight,
    Download,
    Fingerprint,
    Lock,
    PencilLine,
    RefreshCw,
    UserRoundCheck,
    X,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { StatusTag, StatusTone } from '$lib/components/ui/status-tag'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import VaultRegistration from '../provider-vaults/VaultRegistration.svelte'
  import DeviceRecoveryAction from '$lib/components/DeviceRecoveryAction.svelte'
  import {
    DeviceRecoveryKind,
    DeviceRecoveryOffer,
    type DeviceRecoveryRequest,
  } from '$lib/components/device-recovery'
  import {
    KeyringVaultRowState,
    type KeyringVaultRow,
  } from './keyring-card-model'

  let {
    vault,
    row,
    keyringName,
    unlockLabel,
    keyringOpen = false,
    busy = false,
    extension,
    onOpen,
    onUnlock,
    onUseKeyring,
    onManage,
    onClose,
  }: {
    vault: VaultState
    row: KeyringVaultRow
    keyringName: string
    /** The passkey action on a locked vault. */
    unlockLabel: string
    /** The keyring is unlocked: its vault opens as the panel opens, with no
     * key asked for, so the panel offers the vault's own actions. */
    keyringOpen?: boolean
    busy?: boolean
    /** The browser extension for this vault, offered while it is open. */
    extension?: Snippet
    /** Go into the open vault. */
    onOpen: () => void
    /** Unlock with this device's key and stay here: the panel then offers
     * Open vault and the vault's own pages. */
    onUnlock: () => void
    /** The vault belongs to a keyring not in use here. */
    onUseKeyring: () => void
    /** One of this open vault's pages. */
    onManage: (section: WorkspaceSection) => void
    onClose: () => void
  } = $props()

  const label = $derived(row.label || vault.t(I18N_KEYS.WorkspaceVaultFallback))
  const snapshot = $derived(vault.keyringControl.snapshot)
  const open = $derived(row.state === KeyringVaultRowState.Open)
  const dormant = $derived(row.state === KeyringVaultRowState.Dormant)
  /** Access to the vault is being set up: its key is read and the vault
   * decrypted with it, which takes a few seconds for a large vault. */
  const gettingAccess = $derived(
    !open && !dormant && vault.isVerifying,
  )
  /** Why the last unlock did not finish (a cancelled passkey),
   * beside the button that retries it. */
  const unlockError = $derived(
    !open && !dormant ? vault.errorMsg : '',
  )
  /** When this browser's key cannot be unlocked, resetting it is offered
   * here, where the unlock failed. */
  const recovery = $derived.by(() => {
    if (open || dormant) return DeviceRecoveryKind.None
    const request: DeviceRecoveryRequest = {
      status: vault.deviceProtectionStatus,
      unlockFailed: Boolean(unlockError),
    }
    return new DeviceRecoveryOffer(request).kind
  })

  /** Renaming an open vault, in place of its name. */
  let renaming = $state(false)
  let draft = $state('')
  let saving = $state(false)

  function beginRename(): void {
    draft = row.label
    renaming = true
  }

  async function saveRename(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    const label = draft.trim()
    if (!label || label === row.label) {
      renaming = false
      return
    }
    saving = true
    const request: Parameters<typeof vault.renameLocalVault>[0] = {
      storeId: row.storeId,
      label,
    }
    await vault.renameLocalVault(request)
    saving = false
    if (!vault.errorMsg) renaming = false
  }

  const dormantHint = $derived.by(() => {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceVaultPanelKeyDormant,
      replacements: { identity: keyringName },
    }
    return vault.t(request)
  })

</script>

<div
  class="grid min-w-0 grid-cols-1 @container content-start gap-4"
  data-testid="vault-panel-beside"
  data-store-id={row.storeId}
  data-state={row.state}
>
  <header class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3">
    <div class="flex min-w-0 items-start gap-3">
      <span
        class="nk-vault-icon size-10"
        class:nk-vault-icon-open={open}
        aria-hidden="true"
      >
        <svg viewBox="0 0 32 32" class="size-8" fill="none" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true">
          <g stroke="var(--muted-foreground)">
            <path d="M4 4h20l4 4v20H4z" fill="var(--card)" />
            <path d="M8 8h14l2 2v14H8z" fill="var(--tile)" />
            <path d="M6 11h4m-4 10h4m13-8v6" stroke-linecap="round" />
          </g>
          <g stroke="currentColor" transform={open ? 'rotate(-90 16 16)' : 'rotate(0 16 16)'}>
            <path d="M16 14.5h6v3h-6z" fill="currentColor" />
            <circle cx="16" cy="16" r="2.75" fill="var(--card)" />
          </g>
        </svg>
      </span>
      <div class="grid min-w-0 flex-1 grid-cols-1 gap-0.5">
        {#if renaming}
          <form class="flex min-w-0 items-center gap-2" onsubmit={saveRename}>
            <Input
              variant="plain"
              class="h-8 min-w-0 flex-1 border border-border bg-background px-2 text-base font-semibold text-foreground outline-none focus:border-foreground/50"
              aria-label={vault.t(I18N_KEYS.VaultManagerNameLabel)}
              data-testid="vault-panel-name-input"
              {@attach (input: HTMLInputElement) => input.focus()}
              disabled={saving}
              bind:value={draft}
              onkeydown={(event: KeyboardEvent) => {
                if (event.key === 'Escape') renaming = false
              }}
            />
            <Button
              type="submit"
              size="sm"
              data-testid="vault-panel-name-save"
              disabled={saving || !draft.trim()}
            >
              {vault.t(I18N_KEYS.CommonSave)}
            </Button>
          </form>
        {:else}
          <span class="flex min-w-0 flex-wrap items-center gap-1.5">
            <h2
              class="truncate text-lg font-semibold tracking-tight text-foreground"
            >
              {label}
            </h2>
            {#if open}
              <Button
                variant="icon-action"
                class="size-7 flex-none"
                aria-label={vault.t(I18N_KEYS.CommonRename)}
                title={vault.t(I18N_KEYS.CommonRename)}
                data-testid="vault-panel-rename"
                disabled={busy}
                onclick={beginRename}
              >
                <PencilLine class="size-3.5" aria-hidden="true" />
              </Button>
            {/if}
            <StatusTag
              tone={open ? StatusTone.Success : StatusTone.Neutral}
              label={open
                ? vault.t(I18N_KEYS.WorkspaceStatusUnlocked)
                : gettingAccess
                  ? vault.t(I18N_KEYS.WorkspaceVaultGettingAccess)
                  : vault.t(I18N_KEYS.WorkspaceStatusLocked)}
            />
          </span>
        {/if}
        {#if open && vault.providersLoaded && vault.syncProviderCount === 0}
          <p class="text-sm text-muted-foreground" data-testid="vault-panel-local">
            {vault.t(I18N_KEYS.WorkspaceVaultPanelLocalOnly)}
          </p>
        {/if}
      </div>
    </div>
    <span class="col-start-[-2] row-start-1 self-start">

      <Button
        variant="icon-action"
        aria-label={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
        title={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
        data-testid="vault-panel-close"
        onclick={onClose}
      >
        <X class="size-4" aria-hidden="true" />
      </Button>
    </span>
  </header>

  {#if !open}
    <section class="grid w-full max-w-md gap-4" data-testid="vault-panel-key">
      {#if dormant}
        <p class="text-sm text-pretty text-muted-foreground">{dormantHint}</p>
        <Button
          type="button"
          variant="outline"
          class="h-11 w-full"
          data-testid="vault-panel-use-keyring"
          disabled={busy}
          onclick={onUseKeyring}
        >
          <UserRoundCheck class="size-4" />
          {vault.t(I18N_KEYS.WorkspaceUseIdentity)}
        </Button>
      {:else}
        <!-- An unlocked keyring opens its vault as the panel opens, with no
             prompt; only a locked one asks for its key here. -->
        {#if !keyringOpen}
          <Button
            type="button"
            class="h-11 w-full"
            data-testid="vault-panel-unlock"
            disabled={busy}
            onclick={onUnlock}
          >
            <Fingerprint class="size-4" />
            {unlockLabel}
          </Button>
        {/if}
        {#if gettingAccess}
          <div
            class="grid gap-2"
            role="status"
            aria-live="polite"
            data-testid="vault-panel-getting-access"
          >
            <p class="flex items-center gap-2 text-sm text-foreground">
              <RefreshCw
                class="size-3.5 animate-spin text-muted-foreground motion-reduce:animate-none"
                aria-hidden="true"
              />
              {vault.t(I18N_KEYS.WorkspaceVaultPanelGettingAccess)}
            </p>
            <span class="nk-progress-sweep" aria-hidden="true"></span>
            <p class="text-xs text-pretty text-muted-foreground">
              {vault.t(I18N_KEYS.WorkspaceVaultPanelGettingAccessHint)}
            </p>
          </div>
        {/if}
        {#if unlockError}
          <p
            class="text-sm text-pretty text-destructive"
            role="alert"
            data-testid="vault-panel-unlock-error"
          >
            {unlockError}
          </p>
        {/if}
        {#if recovery !== DeviceRecoveryKind.None}
          <DeviceRecoveryAction
            {vault}
            kind={recovery}
            recoveryAppId={vault.deviceId}
          />
        {/if}
      {/if}
    </section>
  {/if}

    {#if !open}
      <p class="text-xs text-muted-foreground">
        {vault.t(gettingAccess ? I18N_KEYS.WorkspaceVaultPanelManageSoon : I18N_KEYS.WorkspaceVaultPanelManageLocked)}
      </p>
    {/if}
  <div class="vault-action-bar">
    {#if open}
      <!-- The open vault's one lead: going in, where its secrets are added. -->
      <Button
        type="button"
        class="min-h-11 max-w-full gap-3 px-4 font-mono text-[0.9375rem] font-semibold"
        disabled={busy}
        onclick={onOpen}
        data-testid="vault-panel-open"
      >
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
          <path d="M2 3h13l3 3v11H2z" stroke-linejoin="round" />
          <circle cx="10" cy="8" r="2" />
          <path d="M10 10v3" stroke-linecap="round" />
        </svg>
        {vault.t(I18N_KEYS.WorkspaceVaultPanelViewSecrets)}
        <span class="grid size-6 shrink-0 place-items-center rounded-full border border-current" aria-hidden="true">
          <ArrowRight class="size-4" />
        </span>
      </Button>
    {/if}
    <div class="vault-actions" data-testid="vault-panel-manage">
      <Button class="vault-action" variant="plain" disabled={busy || !open} onclick={() => onManage(WorkspaceSection.Import)} data-testid="vault-panel-import">
        <Download aria-hidden="true" />
        <span>{vault.t(I18N_KEYS.WorkspaceVaultPanelImport)}</span>
        {#if open}<ChevronRight aria-hidden="true" />{:else}<Lock aria-hidden="true" />{/if}
      </Button>
      {#if open && extension}
        {@render extension()}
      {/if}
    </div>
  </div>
  {#if label !== row.storeId || ((keyringOpen || open) && !dormant && snapshot && snapshot.creation.state === 'Verified')}
    <details class="min-w-0 border-t border-border text-sm text-muted-foreground" data-testid="vault-panel-details">
      <summary class="cursor-pointer py-3 font-medium">{vault.t(I18N_KEYS.WorkspaceVaultPanelDetails)}</summary>
      <div class="grid min-w-0 gap-2">
        {#if (keyringOpen || open) && !dormant && snapshot && snapshot.creation.state === 'Verified'}
          <VaultRegistration {vault} registrations={snapshot.creation.registrations} storeId={row.storeId} />
        {/if}
        {#if label !== row.storeId}
          <span class="break-all font-mono text-[11px] text-muted-foreground">
            {row.storeId}
          </span>
        {/if}
      </div>
    </details>
  {/if}
</div>
