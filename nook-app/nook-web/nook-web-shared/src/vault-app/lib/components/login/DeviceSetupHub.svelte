<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { type StorageProvider } from '$lib/auth/providers'
  import { DeviceJoinMounts } from '$lib/components/add-device/device-join-mounts'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import AuthStorage from '$lib/components/AuthStorage.svelte'
  import { ActiveVaultKind } from '$lib/vault/state/provider.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import GuidedCloudDock from './GuidedCloudDock.svelte'
  import { generate_id } from '$lib/nook'
  import { FirstCloudConnection } from '$lib/vault/provider-connection-progress'
  import { focusAfterRender } from './focus-after-render'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from './DeviceSetupVaultCopy.svelte'
  import SetupCloudPicker from './SetupCloudPicker.svelte'
  import {
    SETUP_CLOUD_SERVICES,
    SetupCloudService,
    type SetupCloudOption,
  } from './setup-cloud-service'

  let {
    vault,
    vaultName,
    vaultActions,
    identityName,
    onOpenVault,
    onManageAccounts,
    onCloudDockChange,
  }: {
    vault: VaultState
    vaultName: string
    vaultActions?: Snippet
    identityName: string
    onOpenVault: () => void
    onManageAccounts: () => void
    onCloudDockChange?: (open: boolean) => void
  } = $props()

  let revisiting = $state(false)
  let configuring = $state<SetupCloudOption | false>(false)
  let connecting = $state(false)
  let attempt: FirstCloudConnection | undefined
  let savedForRetry = $state(false)
  let mounted = true
  const backDisabled = $derived(
    connecting ||
      vault.isVerifying ||
      vault.googleOAuthBusy ||
      vault.icloudOAuthBusy,
  )
  $effect(() => onCloudDockChange?.(Boolean(configuring)))
  let pickedId = $state('')
  let focusPicker = $state(false)
  let serviceTrigger = ''
  let section: HTMLElement

  const mounts = $derived.by(() => {
    const request: ConstructorParameters<typeof DeviceJoinMounts>[0] = {
      mounts: vault.syncProviders,
      replication: vault.vaultArchitecture.replication_type,
    }
    return new DeviceJoinMounts(request).compatible
  })
  const selected = $derived.by(() => {
    const issued = vault.issuedEnrollment
    const preferred =
      pickedId ||
      (issued && issued.providerIds.length === 1 ? issued.providerIds[0] : '')
    if (preferred || issued)
      return mounts.find((mount) => mount.id === preferred) || false
    return mounts.length === 1 ? mounts[0] : false
  })
  const selectedCloud = $derived.by(() => {
    if (!selected) return ''
    const service = SETUP_CLOUD_SERVICES.find((option) =>
      new SetupCloudService(option.kind).matches(selected),
    )
    return service ? vault.t(service.label) : ''
  })
  // A saved offline vault confirms this device. Only the signed identity
  // projection can confirm another physical device; an extension shares one.
  const deviceCount = $derived(
    Math.max(1, vault.identityControl.deviceCount(1)),
  )
  const signed = $derived(vault.identityControl.snapshot)
  const complete = $derived(
    signed !== false &&
      signed.standing === 'member' &&
      deviceCount >= 2 &&
      mounts.some((mount) => mount.syncCheckpoint?.state === 'synced'),
  )
  const joinedDeviceName = $derived(
    signed
      ? signed.devices.find((device) => !device.current)?.apps[0]?.label
      : '',
  )

  $effect(() => {
    if (complete) untrack(() => vault.clearEnrollmentCode())
  })
  onDestroy(() => {
    mounted = false
    onCloudDockChange?.(false)
    vault.clearEnrollmentCode()
  })

  function leaveForAccounts(): void {
    vault.clearEnrollmentCode()
    onManageAccounts()
  }

  function editCloud(): void {
    focusPicker = true
    revisiting = true
  }

  function connection(mountId: string, saved: boolean): FirstCloudConnection {
    const scope = vault.activeVault
    return new FirstCloudConnection(
      mountId,
      () =>
        mounted &&
        vault.isAuthenticated &&
        (scope.kind !== ActiveVaultKind.Open ||
          (vault.activeVault.kind === ActiveVaultKind.Open &&
            vault.activeVault.storeId === scope.storeId)),
      saved,
    )
  }

  function choose(service: SetupCloudOption): void {
    vault.beginAddProvider()
    vault.beginProviderSetup(service.kind)
    attempt = connection(generate_id(), false)
    savedForRetry = attempt.saved
    serviceTrigger = service.testId
    configuring = service
    void focusAfterRender('setup-cloud-title')
  }

  function cancelSetup(): void {
    if (backDisabled) return
    vault.cancelProviderSetup()
    vault.cancelAddProvider()
    attempt = undefined
    configuring = false
    revisiting = true
    vault.dismissError()
    focusPicker = true
    if (serviceTrigger) void focusAfterRender(serviceTrigger)
  }

  function keep(mount: StorageProvider): void {
    const issued = vault.issuedEnrollment
    if (
      issued &&
      (issued.providerIds.length !== 1 ||
        !issued.providerIds.includes(mount.id))
    ) {
      vault.clearEnrollmentCode()
    }
    pickedId = mount.id
    focusPicker = false
    revisiting = false
    void tick().then(() =>
      section
        ?.querySelector<HTMLElement>('[data-testid="setup-back-to-cloud"]')
        ?.focus(),
    )
  }

  function useMount(mount: StorageProvider): void {
    if (mount.syncCheckpoint?.state === 'synced') {
      keep(mount)
      return
    }
    const service = SETUP_CLOUD_SERVICES.find((option) =>
      new SetupCloudService(option.kind).matches(mount),
    )
    if (!service) return
    attempt = connection(mount.id, true)
    savedForRetry = attempt.saved
    serviceTrigger = service.testId
    configuring = service
    void connect()
  }

  async function connect(): Promise<void> {
    const current = attempt
    if (!current || connecting || vault.isVerifying) return
    connecting = true
    try {
      await vault.connectAndSyncStagedProvider(current)
      if (!mounted || attempt !== current) return
      savedForRetry = current.saved
      const connected = mounts.find((mount) => mount.id === current.mountId)
      if (current.complete && connected) {
        configuring = false
        attempt = undefined
        keep(connected)
      } else if (!vault.errorMsg)
        vault.errorMsg = vault.t(I18N_KEYS.AuthStorageSyncFailed)
    } finally {
      connecting = false
    }
  }

  function retry(): void {
    vault.dismissError()
    if (attempt?.saved) void connect()
    else void focusAfterRender('setup-cloud-title')
  }

  function handleKey(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.defaultPrevented || vault.isVerifying)
      return
    if (configuring) {
      event.preventDefault()
      cancelSetup()
    } else if (
      revisiting &&
      selected &&
      selected.syncCheckpoint?.state === 'synced'
    ) {
      event.preventDefault()
      keep(selected)
    }
  }

  let readingMembership = false
  async function checkForJoin(): Promise<void> {
    const snapshot = vault.identityControl.snapshot
    if (
      !vault.enrollmentCode ||
      complete ||
      readingMembership ||
      document.hidden ||
      !vault.isAuthenticated ||
      snapshot === false ||
      snapshot.standing !== 'member'
    )
      return
    readingMembership = true
    try {
      await vault.identityControl.syncWithMounts(snapshot.identityId)
    } finally {
      readingMembership = false
    }
  }
  $effect(() => {
    // Share the ordinary vault sync cadence while an issued invitation is out.
    void vault.lastSync
    void vault.enrollmentCode
    untrack(() => void checkForJoin())
  })
</script>

{#snippet cloudBack()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.FirstRunGuideBackToCloud)}
    disabled={backDisabled}
    onBack={cancelSetup}
    testId="identity-page-back"
  />
{/snippet}

<svelte:window onfocus={() => void checkForJoin()} onkeydown={handleKey} />

<section bind:this={section}>
  {#if complete && !configuring}
    <DeviceSetupGuide
      {vault}
      step={3}
      complete
      {...vaultActions ? { vaultActions } : {}}
      {deviceCount}
      {selectedCloud}
      {...joinedDeviceName ? { joinedDeviceName } : {}}
    />
  {:else if configuring || revisiting || !selected || selected.syncCheckpoint?.state !== 'synced'}
    <DeviceSetupGuide
      {vault}
      step={2}
      {...configuring ? { navigation: cloudBack } : {}}
      deviceCount={configuring ? 0 : deviceCount}
      {...vaultActions && !configuring ? { vaultActions } : {}}
    >
      {#if configuring}
        <GuidedCloudDock
          {vault}
          {vaultName}
          service={configuring}
          onRetry={retry}
          busy={connecting}
          error={vault.errorMsg === vault.t(I18N_KEYS.AuthStorageSyncFailed)
            ? vault.t(I18N_KEYS.FirstRunGuideCloudSyncFailed)
            : vault.errorMsg}
          retryLabel={savedForRetry
            ? ''
            : vault.t(I18N_KEYS.FirstRunGuideEditConnection)}
        >
          <AuthStorage
            {vault}
            cloudSetup
            embedded
            hostBack
            syncProviders={vault.syncProviders}
            manualProviderSync={vault.manualProviderSync}
            isVerifying={vault.isVerifying}
            isInitializing={vault.isInitializing}
            addProviderOpen={vault.addProviderOpen}
            loginSetup={vault.loginSetup}
            onReconnect={connect}
            onBeginSetup={(kind) => vault.beginProviderSetup(kind)}
            onCancelSetup={cancelSetup}
          />
        </GuidedCloudDock>
      {:else}
        <div class="cloud-overview" data-testid="setup-cloud-overview">
          <div class="setup-dock-context">
            <DeviceSetupVaultCopy
              {vault}
              {vaultName}
              caption={vault.t(I18N_KEYS.FirstRunGuideCloudCaption)}
            />
          </div>
          <div class="setup-dock-controls">
            <SetupCloudPicker
              {vault}
              {mounts}
              selectedId={selected &&
              selected.syncCheckpoint?.state === 'synced'
                ? selected.id
                : ''}
              focusCurrent={focusPicker}
              onConnect={choose}
              onKeep={useMount}
            />
          </div>
        </div>
      {/if}
    </DeviceSetupGuide>
  {:else}
    <AddDeviceFlow
      {vault}
      {vaultName}
      {identityName}
      {deviceCount}
      {selectedCloud}
      {...vaultActions ? { vaultActions } : {}}
      preferredMountId={selected.id}
      onBackToCloud={editCloud}
      onBack={onOpenVault}
      onOpenSync={editCloud}
      onManageAccounts={leaveForAccounts}
    />
  {/if}
</section>

<style>
  .cloud-overview {
    width: 100%;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 4fr) minmax(0, 5fr);
    align-items: center;
    gap: 1rem;
  }
  @media (max-width: 640px) {
    .cloud-overview {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.75rem;
    }
  }
</style>
