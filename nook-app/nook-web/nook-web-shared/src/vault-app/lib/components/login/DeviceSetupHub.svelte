<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { type ProviderKind, type StorageProvider } from '$lib/auth/providers'
  import { LoginSetupKind } from '$lib/vault/state/provider.svelte'
  import { DeviceJoinMounts } from '$lib/components/add-device/device-join-mounts'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import AuthStorage from '$lib/components/AuthStorage.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import { focusAfterRender } from './focus-after-render'
  import {
    ProviderSetupName,
    type ProviderSetupNameRequest,
  } from '$lib/components/provider-setup-name'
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
  }: {
    vault: VaultState
    vaultName: string
    vaultActions?: Snippet
    identityName: string
    onOpenVault: () => void
    onManageAccounts: () => void
  } = $props()

  let revisiting = $state(false)
  let configuring = $state(false)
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
  const configuringCloud = $derived.by(() => {
    const request: ProviderSetupNameRequest = {
      vault,
      setup: vault.loginSetup,
      localWords: I18N_KEYS.AuthStorageThisDevice,
    }
    return new ProviderSetupName(request).text()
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
      mounts.length > 0,
  )
  const joinedDeviceName = $derived(
    signed
      ? signed.devices.find((device) => !device.current)?.apps[0]?.label
      : '',
  )

  $effect(() => {
    if (complete) untrack(() => vault.clearEnrollmentCode())
  })
  onDestroy(() => vault.clearEnrollmentCode())

  function leaveForAccounts(): void {
    vault.clearEnrollmentCode()
    onManageAccounts()
  }

  function editCloud(): void {
    focusPicker = true
    revisiting = true
  }

  function choose(kind: ProviderKind): void {
    vault.beginAddProvider()
    vault.beginProviderSetup(kind)
    configuring = true
    void focusAfterRender('setup-cloud-title')
  }

  function cancelSetup(): void {
    if (vault.isVerifying || vault.googleOAuthBusy) return
    vault.cancelProviderSetup()
    vault.cancelAddProvider()
    configuring = false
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

  async function connect(): Promise<void> {
    const setup = vault.loginSetup
    if (setup.kind !== LoginSetupKind.Active) return
    const before = new Set(mounts.map((mount) => mount.id))
    await vault.connectAndSyncStagedProvider()
    if (vault.errorMsg || vault.addProviderOpen) return
    configuring = false
    const service = new SetupCloudService(setup.providerKind)
    const matching = mounts.filter((mount) => service.matches(mount))
    const connected =
      matching.find((mount) => !before.has(mount.id)) ||
      (matching.length === 1 && matching[0])
    if (connected) keep(connected)
  }

  function handleKey(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.defaultPrevented || vault.isVerifying)
      return
    if (configuring) {
      event.preventDefault()
      cancelSetup()
    } else if (revisiting && selected) {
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

<svelte:window onfocus={() => void checkForJoin()} onkeydown={handleKey} />

<section bind:this={section}>
  {#if complete}
    <DeviceSetupGuide
      {vault}
      step={3}
      complete
      {...vaultActions ? { vaultActions } : {}}
      {deviceCount}
      {selectedCloud}
      {...joinedDeviceName ? { joinedDeviceName } : {}}
    />
  {:else if configuring || revisiting || !selected}
    <DeviceSetupGuide
      {vault}
      step={2}
      {deviceCount}
      {...vaultActions ? { vaultActions } : {}}
    >
      {#if configuring}
        <div
          class="setup-dock-row guided-cloud-form"
          data-testid="setup-cloud-form"
        >
          <SetupDockBack
            label={vault.t(I18N_KEYS.FirstRunGuideBackToCloud)}
            onBack={cancelSetup}
            disabled={vault.isVerifying || vault.googleOAuthBusy}
            testId="identity-page-back"
          />
          <div class="setup-dock-context">
            <h2 id="setup-cloud-title" tabindex="-1">{configuringCloud}</h2>
            <p>{vaultName}</p>
          </div>
          <div class="setup-dock-controls">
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
              onBeginSetup={choose}
              onCancelSetup={cancelSetup}
            />
          </div>
        </div>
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
              selectedId={selected ? selected.id : ''}
              focusCurrent={focusPicker}
              onConnect={(service: SetupCloudOption) => {
                serviceTrigger = service.testId
                choose(service.kind)
              }}
              onKeep={keep}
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
  /* The dock already names the selected service and provides the return action. */
  .guided-cloud-form :global(.provider-setup-heading) {
    display: none;
  }
  .guided-cloud-form :global(.provider-setup-section) {
    border: 0;
    background: transparent;
    box-shadow: none;
    overflow: visible;
  }
  .guided-cloud-form :global(.provider-setup-section > button) {
    padding: 0;
    min-height: 44px;
  }
  .guided-cloud-form :global(.provider-setup-section .nk-step-index) {
    display: none;
  }
  .guided-cloud-form :global(.provider-setup-section > button .truncate) {
    white-space: normal;
  }
  .guided-cloud-form :global(.provider-setup-fields) {
    padding: 0.5rem 0 0.75rem;
    border-top: 0;
  }
</style>
