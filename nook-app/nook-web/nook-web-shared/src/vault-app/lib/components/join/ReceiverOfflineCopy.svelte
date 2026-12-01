<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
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
  import { ReceiverStage } from './receiver-stage'

  let {
    vault,
    received,
  }: { vault: VaultState; received: ReceivedVaultAccess } = $props()
  let heading: HTMLElement
  let openButton = $state<HTMLButtonElement>()
  onMount(() => heading.focus())
  let picked = $state('')
  let editedName = $state<string | false>(false)
  let working = $state(false)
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
    grants.find((entry) => entry.storeId === picked) || grants[0],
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
  const stage = $derived(
    receiving
      ? ReceiverStage.Connect
      : saved
      ? ReceiverStage.Saved
      : member && target && vault.deviceProtectionReady
        ? ReceiverStage.SaveOffline
        : ReceiverStage.Connect,
  )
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
    if (authorized.deviceCount === 1)
      return vault.t(I18N_KEYS.FirstRunGuideDeviceLinked)
    const text: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideDevicesLinked,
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
    vault.receivedVaultAccess = false
    vault.errorMsg = ''
    vault.openSection(WorkspaceSection.Identities)
  }

  async function save(): Promise<void> {
    if (
      !target ||
      !member ||
      working ||
      vault.identityControl.busy ||
      !vault.deviceProtectionReady
    )
      return
    const storeId = target.storeId
    const receipt = received
    working = true
    error = ''
    try {
      if (
        editedName &&
        editedName.trim() &&
        editedName.trim() !== member.label
      ) {
        const name: Parameters<typeof vault.identityControl.rename>[0] = {
          appId: member.appId,
          label: editedName.trim(),
        }
        const renamed = await vault.identityControl.rename(name)
        if (renamed.isErr()) {
          error = vault.t(renamed.error.translationKey)
          return
        }
      }
      if (vault.receivedVaultAccess !== receipt || !vault.deviceProtectionReady)
        return
      const result = await vault.identityControl.openVault(storeId)
      if (vault.receivedVaultAccess !== receipt || !vault.deviceProtectionReady)
        return
      if (result.isErr()) {
        error = vault.t(result.error.translationKey)
        return
      }
      if (!vault.localVaults.some((entry) => entry.storeId === storeId)) {
        error = vault.t(I18N_KEYS.ReceiverSaveFailed)
        return
      }
      savedIds.add(storeId)
    } finally {
      working = false
    }
    await tick()
    openButton?.focus()
  }

  async function retry(): Promise<void> {
    working = true
    error = ''
    try {
      const refreshed = await vault.identityControl.syncWithMounts(
        received.identityId,
      )
      if (refreshed.isErr()) error = vault.t(refreshed.error.translationKey)
    } finally {
      working = false
    }
  }

  async function open(): Promise<void> {
    if (!target || !saved || working) return
    const storeId = target.storeId
    working = true
    try {
      if (
        !vault.isAuthenticated ||
        vault.activeVault.kind !== ActiveVaultKind.Open ||
        vault.activeVault.storeId !== storeId
      ) {
        const selected = await vault.chooseLoginVault(storeId)
        if (
          !selected ||
          vault.receivedVaultAccess !== received ||
          !vault.deviceProtectionReady
        )
          return
        vault.useThisBrowser()
        await vault.loadDb()
      }
      if (
        vault.receivedVaultAccess !== received ||
        !vault.isAuthenticated ||
        vault.errorMsg ||
        vault.activeVault.kind !== ActiveVaultKind.Open ||
        vault.activeVault.storeId !== storeId
      )
        return
      vault.receivedVaultAccess = false
      vault.openSection(WorkspaceSection.Vault)
    } finally {
      working = false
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
  <ReceiverSetupGuide {vault} {stage} {fromInvite} navigation={backControl}>
    <h2 class="sr-only" tabindex="-1" bind:this={heading}>
      {vault.t(
        stage === ReceiverStage.Saved
          ? I18N_KEYS.ReceiverSaved
          : stage === ReceiverStage.SaveOffline
            ? I18N_KEYS.ReceiverSaveOffline
            : I18N_KEYS.ReceiverConnectDevice,
      )}
    </h2>
    {#if !receiving && grants.length > 1}
      <fieldset
        class="grid w-full gap-2"
        disabled={working}
        data-testid="receiver-vault-choice"
      >
        <legend>{vault.t(I18N_KEYS.ReceiverChooseVault)}</legend>
        {#each grants as grant (grant.storeId)}
          <label class="flex gap-2 items-center">
            <input
              type="radio"
              name="received-vault"
              value={grant.storeId}
              checked={grant.storeId === target?.storeId}
              onchange={() => {
                picked = grant.storeId
                error = ''
              }}
            />
            <span>{label(grant.storeId)}</span>
          </label>
        {/each}
      </fieldset>
    {/if}
    {#if receiving}
      <ReceiverConnectionStatus message={vault.t(I18N_KEYS.ReceiverConnecting)} />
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
                class="device-setup-primary"
                disabled={working ||
                  vault.identityControl.busy ||
                  !vault.deviceProtectionReady}
                data-testid="receiver-save-offline"
                >{vault.t(I18N_KEYS.ReceiverSaveOffline)}</button
              >
            </form>
          {/if}
        </div>
      </div>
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
      {#if stage === ReceiverStage.Saved && member && member.label}<span>{member.label} · {cloud}</span
        >{/if}
      {#if stage === ReceiverStage.Saved && countLabel}<span
          role="status"
          data-testid="receiver-device-count">{countLabel}</span
        >{/if}
    {/snippet}
  </ReceiverSetupGuide>
</section>
