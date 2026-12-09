<script lang="ts">
  import { VaultCountMessage, vault_count_message_key } from "$app-wasm"
  import { onMount, tick, untrack } from 'svelte'
  import { Vault } from '@lucide/svelte'
  import { PaintOpportunity } from '$lib/runtime/paint-opportunity'
  import { SvelteSet } from 'svelte/reactivity'
  import { provider_setup_name_key } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    ReceiverAccessSource,
    type ReceivedVaultAccess,
  } from '$lib/vault/state/session.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { ActiveVaultKind } from '$lib/vault/state/provider.svelte'
  import DeviceSetupVaultCopy from '$lib/components/login/DeviceSetupVaultCopy.svelte'
  import SetupDockBack from '../login/SetupDockBack.svelte'
  import ReceiverSetupGuide from './ReceiverSetupGuide.svelte'
  import ReceiverConnectionStatus from './ReceiverConnectionStatus.svelte'
  import {
    ReceiverJoinStep,
    ReceiverStage,
    ReceiverTransferPhase,
  } from './receiver-stage'

  let {
    vault,
    received,
  }: { vault: VaultState; received: ReceivedVaultAccess } = $props()
  let heading: HTMLElement
  let openButton = $state<HTMLButtonElement>()
  let syncButton = $state<HTMLButtonElement>()
  onMount(() => heading.focus())
  let picked = $state('')
  let editedName = $state<string | false>(false)
  type Transfer = {
    phase: ReceiverTransferPhase
    label: string
    name: string
  }
  let transfer = $state.raw<Transfer | false>(false)
  let refreshing = $state(false)
  const working = $derived(Boolean(transfer) || refreshing)
  let error = $state('')
  const savedIds = new SvelteSet<string>()
  const initiallyHeld = untrack(
    () => new SvelteSet(vault.localVaults.map((entry) => entry.storeId)),
  )
  const signed = $derived(vault.identityControl.snapshot)
  const authorized = $derived(
    signed &&
      signed.identityId === received.identityId &&
      signed.standing === 'member'
      ? signed
      : false,
  )
  const member = $derived(
    authorized
      ? authorized.members.find((app) => app.isCurrentInstallation)
      : false,
  )
  const grants = $derived(
    authorized
      ? authorized.vaults.filter((entry) => entry.grantedToCurrentInstallation)
      : [],
  )
  const target = $derived(
    picked ? grants.find((entry) => entry.storeId === picked) : grants[0],
  )
  const fromInvite = $derived(
    received.source === ReceiverAccessSource.Invitation,
  )
  const saved = $derived(
    Boolean(
      member &&
      target &&
      (savedIds.has(target.storeId) || initiallyHeld.has(target.storeId)) &&
      vault.localVaults.some((entry) => entry.storeId === target?.storeId),
    ),
  )
  const receiving = $derived(fromInvite && vault.isInviteBusy)
  const stage = $derived.by(() => {
    if (receiving) return ReceiverStage.Connect
    if (transfer)
      return transfer.phase === ReceiverTransferPhase.Open
        ? ReceiverStage.Saved
        : ReceiverStage.SaveOffline
    if (saved && vault.deviceProtectionReady) return ReceiverStage.Saved
    return member && target && vault.deviceProtectionReady
      ? ReceiverStage.SaveOffline
      : ReceiverStage.Connect
  })
  const deviceName = $derived(
    editedName === false ? (member && member.label) || '' : editedName,
  )
  const cloud = $derived.by(() => {
    const request: Parameters<typeof provider_setup_name_key>[0] = {
      kind: received.cloud,
      thisBrowserKey: I18N_KEYS.FirstRunGuideCloudSync,
    }
    return vault.t(provider_setup_name_key(request))
  })
  const caption = $derived.by(() => {
    if (saved) return vault.t(I18N_KEYS.ReceiverAvailableOffline)
    const text: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ReceiverFoundIn,
      replacements: { cloud },
    }
    return vault.t(text)
  })
  const countLabel = $derived.by(() => {
    if (!authorized || authorized.deviceCount === 0) return ''
    const text: Parameters<typeof vault.t>[0] = {
      key: vault_count_message_key(VaultCountMessage.LinkedDevices, authorized.deviceCount),
      replacements: { count: String(authorized.deviceCount) },
    }
    return vault.t(text)
  })

  $effect(() => {
    if (!authorized) return
    const held = new SvelteSet(vault.localVaults.map((entry) => entry.storeId))
    void untrack(() => vault.identityControl.readAwayVaultNames(held))
  })

  function label(storeId: string): string {
    const local = vault.localVaults.find((entry) => entry.storeId === storeId)
    if (local)
      return local.display_label(vault.t(I18N_KEYS.LoginVaultPickerUnnamed))
    const remote = vault.identityControl.awayVaultNames.get(storeId)
    return remote?.state === 'named' ? remote.name : storeId
  }

  function back(): void {
    if (working || receiving) return
    vault.errorMsg = ''
    vault.openSection(WorkspaceSection.Identities)
    if (!vault.errorMsg) vault.receivedVaultAccess = false
  }

  function currentOperation(
    storeId?: string,
  ): (afterUnlock?: boolean) => boolean {
    const receipt = received
    const epoch = vault.sessionEpoch
    const device = vault.deviceId
    return (afterUnlock = false) => {
      if (
        vault.receivedVaultAccess !== receipt ||
        vault.deviceId !== device ||
        !vault.deviceProtectionReady
      )
        return false
      if (vault.sessionEpoch === epoch) return true
      // Opening the chosen vault advances the epoch once. Locking or switching
      // identity also discards the receipt, so neither can complete this action.
      return (
        afterUnlock &&
        vault.sessionEpoch === epoch + 1 &&
        vault.isAuthenticated &&
        vault.activeVault.kind === ActiveVaultKind.Open &&
        vault.activeVault.storeId === storeId &&
        Boolean(authorized && member)
      )
    }
  }

  async function focusRestored(
    button: ReceiverTransferPhase.Open | ReceiverTransferPhase.Sync,
  ): Promise<void> {
    await tick()
    if (
      document.activeElement === document.body ||
      document.activeElement === heading
    ) {
      const options: FocusOptions = { preventScroll: true }
      const target =
        button === ReceiverTransferPhase.Open ? openButton : syncButton
      target?.focus(options)
    }
  }

  function clearError(): void {
    error = ''
    vault.errorMsg = ''
  }

  async function save(): Promise<void> {
    if (
      !target ||
      !member ||
      working ||
      receiving ||
      vault.identityControl.busy ||
      !vault.deviceProtectionReady
    )
      return

    const storeId = target.storeId
    const appId = member.appId
    const name = deviceName.trim()
    const rename = Boolean(name && name !== member.label)
    const context = { label: label(storeId), name: deviceName }
    picked = storeId
    const current = currentOperation(storeId)
    transfer = {
      ...context,
      phase: rename ? ReceiverTransferPhase.Rename : ReceiverTransferPhase.Sync,
    }
    clearError()
    try {
      await PaintOpportunity.next()
      if (!current()) return
      if (rename) {
        const request: Parameters<typeof vault.identityControl.rename>[0] = {
          appId,
          label: name,
          receiver: received,
        }
        const renamed = await vault.identityControl.rename(request)
        if (!current()) return
        if (renamed.isErr()) {
          error = vault.t(renamed.error.translationKey)
          return
        }
        transfer = { ...context, phase: ReceiverTransferPhase.Sync }
        await PaintOpportunity.next()
        if (!current()) return
      }
      const result = await vault.identityControl.openVault(storeId)
      if (!current(result.isOk())) return
      if (result.isErr()) {
        error = vault.t(result.error.translationKey)
        return
      }
      if (!vault.localVaults.some((entry) => entry.storeId === storeId)) {
        error = vault.t(I18N_KEYS.ReceiverSaveFailed)
        return
      }
      savedIds.add(storeId)
    } catch {
      if (current()) error = vault.t(I18N_KEYS.ReceiverSaveFailed)
    } finally {
      transfer = false
      if (current(true))
        await focusRestored(
          savedIds.has(storeId)
            ? ReceiverTransferPhase.Open
            : ReceiverTransferPhase.Sync,
        )
    }
  }

  async function retry(): Promise<void> {
    if (working || !vault.deviceProtectionReady) return
    const current = currentOperation()
    refreshing = true
    clearError()
    try {
      const refreshed = await vault.identityControl.syncWithMounts(
        received.identityId,
      )
      if (current() && refreshed.isErr())
        error = vault.t(refreshed.error.translationKey)
    } catch {
      if (current()) error = vault.t(I18N_KEYS.ExistingBackupUnconfirmed)
    } finally {
      refreshing = false
    }
  }

  async function open(): Promise<void> {
    if (!target || !saved || working || !vault.deviceProtectionReady) return
    const storeId = target.storeId
    const current = currentOperation(storeId)
    transfer = {
      phase: ReceiverTransferPhase.Open,
      label: label(storeId),
      name: deviceName,
    }
    clearError()
    try {
      await PaintOpportunity.next()
      if (!current()) return
      if (
        !vault.isAuthenticated ||
        vault.activeVault.kind !== ActiveVaultKind.Open ||
        vault.activeVault.storeId !== storeId
      ) {
        const selected = await vault.chooseLoginVault(storeId)
        if (!current()) return
        if (!selected) {
          error = vault.errorMsg || vault.t(I18N_KEYS.ReceiverOpenFailed)
          return
        }
        vault.useThisBrowser()
        await vault.loadDb()
      }
      if (!current(true)) return
      if (
        !member ||
        target?.storeId !== storeId ||
        !vault.isAuthenticated ||
        vault.errorMsg ||
        vault.activeVault.kind !== ActiveVaultKind.Open ||
        vault.activeVault.storeId !== storeId
      ) {
        error = vault.errorMsg || vault.t(I18N_KEYS.ReceiverOpenFailed)
        return
      }
      vault.openSection(WorkspaceSection.Vault)
      if (vault.errorMsg) error = vault.errorMsg
      else if (current(true)) vault.receivedVaultAccess = false
    } catch {
      if (current(true)) error = vault.t(I18N_KEYS.ReceiverOpenFailed)
    } finally {
      transfer = false
      if (current(true)) await focusRestored(ReceiverTransferPhase.Open)
    }
  }
</script>

{#snippet backControl()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.ReceiverBackVaults)}
    disabled={working || vault.isInviteBusy}
    onBack={back}
    testId="receiver-back-vaults"
  />
{/snippet}

<section data-testid="receiver-offline-copy">
  <ReceiverSetupGuide
    {vault}
    {stage}
    {fromInvite}
    joinStep={ReceiverJoinStep.Sync}
    pending={receiving || working}
    navigation={backControl}
  >
    <h2 class="sr-only" tabindex="-1" bind:this={heading}>
      {vault.t(
        stage === ReceiverStage.Saved
          ? I18N_KEYS.ReceiverSaved
          : stage === ReceiverStage.SaveOffline
            ? I18N_KEYS.ReceiverSaveOffline
            : I18N_KEYS.ReceiverConnectDevice,
      )}
    </h2>
    {#if !receiving && !transfer && (grants.length > 1 || (picked && !target && grants.length))}
      <fieldset
        class="vault-choice"
        disabled={working}
        data-testid="receiver-vault-choice"
      >
        <legend>{vault.t(I18N_KEYS.ReceiverChooseVault)}</legend>
        {#each grants as grant (grant.storeId)}
          <label class="vault-option">
            <input
              type="radio"
              class="row-input"
              name="received-vault"
              value={grant.storeId}
              checked={grant.storeId === target?.storeId}
              onchange={() => {
                picked = grant.storeId
                error = ''
              }}
            />
            <span class="vault-mark" aria-hidden="true"
              ><Vault size={16} strokeWidth={1.75} /></span
            >
            <span class="vault-name">{label(grant.storeId)}</span>
            <span class="vault-radio" aria-hidden="true"></span>
          </label>
        {/each}
      </fieldset>
    {/if}
    {#if receiving}
      <ReceiverConnectionStatus
        message={vault.t(I18N_KEYS.ReceiverConnecting)}
      />
    {:else if transfer}
      <div class="setup-dock-row">
        <div class="setup-dock-context">
          <DeviceSetupVaultCopy {vault} vaultName={transfer.label} {caption} />
        </div>
        <div class="setup-dock-controls">
          {#if transfer.name}<p class="text-sm">{transfer.name}</p>{/if}
          <ReceiverConnectionStatus
            testId="receiver-sync-status"
            message={vault.t(
              transfer.phase === ReceiverTransferPhase.Rename
                ? I18N_KEYS.ReceiverSavingName
                : transfer.phase === ReceiverTransferPhase.Open
                  ? I18N_KEYS.ReceiverOpening
                  : I18N_KEYS.ReceiverSyncing,
            )}
          />
        </div>
      </div>
    {:else if target && member}
      <div class="setup-dock-row">
        <div class="setup-dock-context">
          <DeviceSetupVaultCopy
            {vault}
            vaultName={label(target.storeId)}
            {caption}
          />
        </div>
        <div class="setup-dock-controls">
          {#if saved}
            <button
              type="button"
              class="device-setup-primary"
              onclick={open}
              bind:this={openButton}
              disabled={working}
              data-testid="receiver-open-vault"
              >{vault.t(I18N_KEYS.ExtensionActionOpenVault)}</button
            >
          {:else}
            <form
              class="grid min-w-0 gap-2"
              onsubmit={(event) => {
                event.preventDefault()
                void save()
              }}
            >
              <label class="grid gap-1 text-sm"
                >{vault.t(I18N_KEYS.ReceiverDeviceName)}
                <input
                  class="device-setup-input"
                  value={deviceName}
                  placeholder={vault.t(I18N_KEYS.JoinThisDevice)}
                  oninput={(event) => (editedName = event.currentTarget.value)}
                  disabled={working}
                  data-testid="receiver-device-name"
                />
              </label>
              <button
                type="submit"
                bind:this={syncButton}
                class="device-setup-primary"
                disabled={working ||
                  vault.identityControl.busy ||
                  !vault.deviceProtectionReady}
                data-testid="receiver-save-offline"
                >{vault.t(I18N_KEYS.ReceiverSyncHere)}</button
              >
            </form>
          {/if}
        </div>
      </div>
    {:else if member && grants.length && !target}
      <p>{vault.t(I18N_KEYS.ReceiverChooseVault)}</p>
    {:else if vault.isInviteBusy || working}
      <p role="status">{vault.t(I18N_KEYS.JoinSubmitting)}</p>
    {:else}
      <p role="status">
        {vault.t(
          authorized
            ? I18N_KEYS.ReceiverNoVaults
            : fromInvite
              ? I18N_KEYS.ReceiverUnavailableHint
              : I18N_KEYS.ExistingBackupUnconfirmed,
        )}
      </p>
      <button
        class="device-setup-primary"
        type="button"
        onclick={retry}
        data-testid="receiver-retry">{vault.t(I18N_KEYS.ReceiverRetry)}</button
      >
    {/if}
    {#if error || vault.errorMsg}<p role="alert" data-testid="vault-error">
        {error || vault.errorMsg}
      </p>{/if}
    {#snippet footer()}
      {#if stage === ReceiverStage.Saved && member && member.label}<span
          >{member.label} · {cloud}</span
        >{/if}
      {#if stage === ReceiverStage.Saved && countLabel}<span
          role="status"
          data-testid="receiver-device-count">{countLabel}</span
        >{/if}
    {/snippet}
  </ReceiverSetupGuide>
</section>

<style>
  /* One vault to copy here: the same single-choice list as the sender's
     "Who joins", with the picked row on the titanium edge. */
  .vault-choice {
    display: grid;
    width: 100%;
    max-width: 36rem;
    min-width: 0;
    gap: 0;
  }
  .vault-choice legend {
    margin-bottom: 0.5rem;
    color: var(--setup-ink);
    font-size: 0.9375rem;
    font-weight: 600;
  }
  /* The radio covers its whole row, invisible: a click or tap anywhere on
     the row lands on the input itself. */
  .row-input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .vault-option {
    display: grid;
    position: relative;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.875rem;
    min-height: 3.25rem;
    margin-top: -1px;
    padding: 0.5rem 1rem 0.5rem 0.75rem;
    border: 1px solid var(--setup-dim);
    border-inline-start: 2px solid var(--setup-dim);
    background: var(--setup-canvas);
    color: var(--setup-ink);
    cursor: pointer;
  }
  .vault-choice legend + .vault-option {
    margin-top: 0;
  }
  .vault-option:hover {
    background: var(--setup-action);
  }
  .vault-option:has(input:checked) {
    border-inline-start-color: var(--primary);
    background: var(--setup-action);
  }
  .vault-option:has(input:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: -2px;
  }
  .vault-mark {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    background: var(--setup-action);
  }
  .vault-name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .vault-radio {
    display: grid;
    place-items: center;
    width: 1.125rem;
    height: 1.125rem;
    border: 1px solid var(--setup-quiet);
  }
  .vault-radio::after {
    content: '';
    width: 0.5rem;
    height: 0.5rem;
  }
  .vault-option:has(input:checked) .vault-radio {
    border-color: var(--setup-ink);
  }
  .vault-option:has(input:checked) .vault-radio::after {
    background: var(--setup-ink);
  }
</style>
