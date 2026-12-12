<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { onDestroy, setContext, tick, untrack } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { ProviderKind, StorageProvider } from '$lib/auth/providers'
  import { DeviceJoinMounts } from '$lib/components/add-device/device-join-mounts'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import AuthStorage from '$lib/components/AuthStorage.svelte'
  import OptionDivider from '$lib/components/provider-vaults/OptionDivider.svelte'
  import { ActiveVaultKind } from '$lib/vault/state/provider.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import {
    GuidedCloudCreation,
    type CloudCreationChoice,
  } from './guided-cloud-creation'
  import SeparateKeyNotice from './SeparateKeyNotice.svelte'
  import type { DeviceProtectionPinEntry } from '../device-protection-gate-state'
  import DeviceProtectionPinForm from '../DeviceProtectionPinForm.svelte'
  import LoginVaultNameForm from './LoginVaultNameForm.svelte'
  import { VaultNameHint } from './login-vault-name-form'
  import SetupDockBack from './SetupDockBack.svelte'
  import GuidedCloudDock from './GuidedCloudDock.svelte'
  import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
  import { generate_id } from '$lib/nook'
  import {
    FirstCloudConnection,
    type FirstCloudConnectionOptions,
  } from '$lib/vault/provider-connection-progress'
  import { focusAfterRender } from './focus-after-render'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { LocalSetupStep } from './local-setup-step'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from './DeviceSetupVaultCopy.svelte'
  import { GuidedDriveConsent } from './guided-drive-consent.svelte'
  import SetupCloudPicker from './SetupCloudPicker.svelte'
  import SetupSubProgress from './SetupSubProgress.svelte'
  import {
    SETUP_CLOUD_SERVICES,
    SetupCloudService,
    SetupCloudBrand,
    type SetupCloudOption,
  } from './setup-cloud-service'

  let {
    vault,
    vaultName,
    identityName,
    onOpenVault,
    onManageAccounts,
    onCloudDockChange,
    onCloudKeptChange,
    freshDiscovery = false,
    onBackToStorage,
  }: {
    vault: VaultState
    vaultName: string
    identityName: string
    onOpenVault: () => void
    onManageAccounts: () => void
    freshDiscovery?: boolean
    onBackToStorage?: () => void
    onCloudDockChange?: (open: boolean) => void
    onCloudKeptChange?: (kept: boolean) => void
  } = $props()

  const drive = setContext(
    GuidedDriveConsent,
    new GuidedDriveConsent(untrack(() => vault)),
  )

  const firstRun = new FirstRunActions(untrack(() => vault))
  let naming = $state.raw<CloudCreationChoice | false>(false)
  let preparing = $state(false)
  let firstName = $state('')
  let nameDraft = $state.raw<
    { draft: CloudCreationChoice['draft']; label: string } | false
  >(false)
  const discovering = $derived(freshDiscovery && !vault.isAuthenticated)
  const displayedName = $derived(discovering ? '' : firstName || vaultName)
  $effect(() => {
    if (preparing) return
    if (nameDraft && nameDraft.draft !== vault.providerDraft) nameDraft = false
    if (naming && naming.draft !== vault.providerDraft) naming = false
  })
  if (untrack(() => freshDiscovery)) {
    setContext(
      GuidedCloudCreation,
      new GuidedCloudCreation((choice) => {
        if (
          !discovering ||
          choice.draft !== vault.providerDraft ||
          backDisabled
        )
          return
        naming = choice
        void focusAfterRender('login-vault-name')
      }),
    )
  }

  async function submitName(label: string): Promise<void> {
    const choice = naming
    if (
      !choice ||
      backDisabled ||
      !discovering ||
      choice.draft !== vault.providerDraft
    )
      return
    firstName = label
    preparing = true
    try {
      await choice.prepare()
    } finally {
      preparing = false
    }
  }

  let revisiting = $state(false)
  let returnedToReady = $state(false)
  let configuring = $state<SetupCloudOption | false>(false)
  let connecting = $state(false)
  let inventoryBusy = $state(false)
  let attempt: FirstCloudConnection | false = false
  let savedForRetry = $state(false)
  let mounted = true
  const backDisabled = $derived(
    preparing ||
      connecting ||
      inventoryBusy ||
      vault.isVerifying ||
      (configuring &&
        configuring.brand === SetupCloudBrand.Drive &&
        vault.googleOAuthBusy) ||
      vault.icloudOAuthBusy,
  )
  $effect(() => onCloudDockChange?.(Boolean(configuring)))
  let pickedId = $state('')
  let cloudIntent = $state(
    WorkspaceLocation.current(WorkspaceRoute.Setup).cloudPicker,
  )
  let focusPicker = $state(untrack(() => cloudIntent))
  let serviceTrigger = ''
  let section: HTMLElement

  const mounts = $derived.by(() => {
    const request: ConstructorParameters<typeof DeviceJoinMounts>[0] = {
      mounts: vault.syncProviders,
      replication: vault.vaultArchitecture.replication_type,
    }
    return new DeviceJoinMounts(request).compatible
  })
  const hasSyncedCloud = $derived(
    mounts.some((mount) => mount.syncCheckpoint?.state === 'synced'),
  )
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
  const signed = $derived(vault.identityControl.snapshot)
  const deviceCount = $derived(
    hasSyncedCloud && signed && signed.standing === 'member'
      ? signed.deviceCount
      : 0,
  )
  const complete = $derived(deviceCount >= 2)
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
    onCloudKeptChange?.(false)
    vault.clearEnrollmentCode()
  })

  function leaveForAccounts(): void {
    vault.clearEnrollmentCode()
    onManageAccounts()
  }

  function skipToKeyrings(): void {
    vault.clearEnrollmentCode()
    vault.openSection(WorkspaceSection.Identities)
  }

  function syncCloudIntent(): void {
    const next = WorkspaceLocation.current(WorkspaceRoute.Setup).cloudPicker
    const leavingConsent =
      configuring &&
      configuring.brand === SetupCloudBrand.Drive &&
      vault.googleOAuthBusy &&
      !inventoryBusy &&
      !connecting &&
      !vault.isVerifying
    if (
      cloudIntent &&
      !next &&
      !hasSyncedCloud &&
      (!backDisabled || leavingConsent)
    ) {
      if (configuring) closeSetup()
      revisiting = false
      returnedToReady = true
      void focusAfterRender('setup-start-cloud')
    }
    cloudIntent = next
  }

  function showCloudPicker(show: boolean): void {
    const next = show
      ? WorkspaceLocation.cloudSetup
      : new WorkspaceLocation(WorkspaceRoute.Setup)
    const navigation = next.navigate()
    if (navigation.isErr()) {
      vault.errorMsg = vault.t(navigation.error.translationKey)
      return
    }
    syncCloudIntent()
    returnedToReady = !show
    revisiting = false
    focusPicker = show
    if (!show) void focusAfterRender('setup-start-cloud')
  }

  function editCloud(): void {
    focusPicker = true
    revisiting = true
  }

  function connection(savedMountId?: string): FirstCloudConnection {
    const epoch = vault.sessionEpoch
    const scope = vault.activeVault
    const options: FirstCloudConnectionOptions = {
      mountId: savedMountId || generate_id(),
      current: () =>
        mounted &&
        epoch === vault.sessionEpoch &&
        (vault.isAuthenticated ||
          (discovering && vault.deviceProtectionReady)) &&
        (scope.kind !== ActiveVaultKind.Open ||
          (vault.activeVault.kind === ActiveVaultKind.Open &&
            vault.activeVault.storeId === scope.storeId)),
      saved: Boolean(savedMountId),
    }
    return new FirstCloudConnection(options)
  }

  function driveScope(scope: FirstCloudConnection): () => boolean {
    const identity = vault.identityControl.snapshot
    const location = window.location.href
    return () => {
      const current = vault.identityControl.snapshot
      return (
        attempt === scope &&
        scope.current() &&
        (!identity ||
          (current && identity.identityId === current.identityId)) &&
        window.location.href === location
      )
    }
  }

  function choose(service: SetupCloudOption): void {
    if (configuring || backDisabled) return
    vault.beginAddProvider()
    vault.beginProviderSetup(service.kind)
    attempt = connection()
    savedForRetry = attempt.saved
    serviceTrigger = service.testId
    configuring = service
    if (service.brand === SetupCloudBrand.Drive)
      drive.enter(driveScope(attempt))
    void focusAfterRender('setup-cloud-title')
  }

  function cancelSetup(): void {
    if (backDisabled) return
    if (firstRun.keyring.needsPin) {
      firstRun.keyring.needsPin = false
      vault.dismissError()
      void focusAfterRender('login-vault-name')
    } else if (naming) {
      naming = false
      vault.dismissError()
      void focusAfterRender('guided-inventory-title')
    } else closeSetup()
  }

  function leavePicker(): void {
    if (backDisabled) return
    if (discovering) onBackToStorage?.()
    else if (freshDiscovery) finishCreation()
    else {
      const location = WorkspaceLocation.current(WorkspaceRoute.Setup)
      if (location.fromOverview) vault.openSection(WorkspaceSection.Overview)
      else if (location.fromKeyring) vault.openSection(WorkspaceSection.Identities)
      else showCloudPicker(false)
    }
  }

  function finishCreation(): void {
    vault.firstRun = FirstRunStage.Off
    vault.openSection(WorkspaceSection.Setup)
  }

  function closeSetup(): void {
    naming = false
    nameDraft = false
    if (discovering) firstName = ''
    if (configuring && configuring.brand === SetupCloudBrand.Drive)
      drive.leave()
    vault.cancelProviderSetup()
    vault.cancelAddProvider()
    attempt = false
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
    if (cloudIntent) {
      const navigation = new WorkspaceLocation(WorkspaceRoute.Setup).navigate()
      if (navigation.isErr()) {
        vault.errorMsg = vault.t(navigation.error.translationKey)
        return
      }
    }
    syncCloudIntent()
    pickedId = mount.id
    onCloudKeptChange?.(true)
    focusPicker = false
    revisiting = false
    void tick().then(() =>
      section
        ?.querySelector<HTMLElement>('[data-testid="setup-back-to-cloud"]')
        ?.focus(),
    )
  }

  function useMount(mount: StorageProvider): void {
    if (backDisabled) return
    if (mount.syncCheckpoint?.state === 'synced') {
      keep(mount)
      return
    }
    const service = SETUP_CLOUD_SERVICES.find((option) =>
      new SetupCloudService(option.kind).matches(mount),
    )
    if (!service) return
    attempt = connection(mount.id)
    savedForRetry = attempt.saved
    serviceTrigger = service.testId
    configuring = service
    void connect()
  }

  async function connect(): Promise<void> {
    if (!attempt || !attempt.current() || connecting || vault.isVerifying)
      return
    if (discovering) {
      // Only the submitted name form may commit the staged key and vault.
      if (!naming || !preparing || !firstName) return
      // Drive and iCloud bind the chosen target before calling connect.
      // A cancelled ceremony or a PIN prompt must retry that exact target.
      if (naming.draft !== vault.providerDraft) {
        naming = { draft: vault.providerDraft, prepare: connect }
        nameDraft = { draft: vault.providerDraft, label: firstName }
      }
      const created = await firstRun.createCloudVault(firstName)
      if (
        !mounted ||
        (!created &&
          (!naming ||
            naming.draft !== vault.providerDraft ||
            !discovering ||
            !vault.deviceProtectionReady))
      )
        return
      attempt = connection()
      if (configuring && configuring.brand === SetupCloudBrand.Drive)
        drive.updateScope(driveScope(attempt))
      if (!created) return
      naming = false
    }
    const current = attempt
    connecting = true
    try {
      await vault.connectAndSyncStagedProvider(current)
      if (attempt !== current || !current.current()) return
      savedForRetry = current.saved
      const connected = mounts.find((mount) => mount.id === current.mountId)
      if (current.complete && connected) {
        configuring = false
        attempt = false
        keep(connected)
        if (freshDiscovery) finishCreation()
      } else if (!vault.errorMsg)
        vault.errorMsg = vault.t(I18N_KEYS.AuthStorageSyncFailed)
    } finally {
      connecting = false
    }
  }

  function retry(): void {
    vault.dismissError()
    if (attempt && attempt.saved) void connect()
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
    } else if (
      !hasSyncedCloud &&
      (freshDiscovery ||
        cloudIntent ||
        revisiting ||
        (mounts.length && !returnedToReady))
    ) {
      event.preventDefault()
      leavePicker()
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
    label={vault.t(
      naming ? I18N_KEYS.CommonBack : I18N_KEYS.FirstRunGuideBackToCloud,
    )}
    disabled={backDisabled}
    onBack={cancelSetup}
    testId="identity-page-back"
  />
{/snippet}

{#snippet completedBack()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.AddDeviceBackToCloud)}
    testId="setup-back-to-cloud"
    disabled={backDisabled}
    onBack={editCloud}
  />
{/snippet}

{#snippet openVault()}
  <Button
    variant="plain"
    class="setup-vault-action"
    data-testid="setup-open-vault"
    onclick={onOpenVault}
  >
    {vault.t(I18N_KEYS.WorkspaceVaultPanelOpen)}<span class="sr-only">
      · {vaultName}</span
    >
  </Button>
{/snippet}

{#snippet pickerBack()}
  {#if !hasSyncedCloud}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="setup-back-to-ready"
      disabled={backDisabled}
      onBack={leavePicker}
    />
  {:else if selected && selected.syncCheckpoint?.state === 'synced'}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="setup-back-to-invite"
      disabled={backDisabled}
      onBack={() => keep(selected)}
    />
  {:else}
    <SetupDockBack
      label={vault.t(I18N_KEYS.WorkspaceBackToVault)}
      testId="setup-back-to-vault"
      disabled={backDisabled}
      onBack={onOpenVault}
    />
  {/if}
{/snippet}

<svelte:window
  onpopstate={syncCloudIntent}
  onfocus={() => void checkForJoin()}
  onkeydown={handleKey}
/>

<section bind:this={section}>
  {#if complete && !configuring && !revisiting && !cloudIntent}
    <DeviceSetupGuide
      {vault}
      step={3}
      complete
      navigation={completedBack}
      vaultActions={openVault}
      {deviceCount}
      {selectedCloud}
      {...joinedDeviceName ? { joinedDeviceName } : {}}
    />
  {:else if !freshDiscovery && !configuring && !cloudIntent && !revisiting && !hasSyncedCloud && (!mounts.length || returnedToReady)}
    <LocalSetupStage
      {vault}
      step={LocalSetupStep.Ready}
      focusOnReturn="setup-start-cloud"
    >
      <div class="setup-dock-row">
        <div class="setup-dock-context">
          <h2>{vaultName}</h2>
          <p role="status" data-testid="setup-local-status">
            {vault.t(I18N_KEYS.FirstRunGuideLocalStatus)}
          </p>
        </div>
        <div class="setup-dock-controls">
          <Button
            variant="setup"
            id="setup-start-cloud"
            data-testid="setup-start-cloud"
            aria-describedby="setup-cloud-benefit"
            onclick={() => showCloudPicker(true)}
          >
            {vault.t(I18N_KEYS.FirstRunGuideConnectCloud)}
          </Button>
          <p class="cloud-benefit" id="setup-cloud-benefit">
            {vault.t(I18N_KEYS.FirstRunGuideCloudBenefit)}
          </p>
          <OptionDivider {vault} />
          <Button
            variant="setup-secondary"
            class="open-local"
            data-testid="setup-open-vault"
            onclick={onOpenVault}
            >{vault.t(I18N_KEYS.FirstRunGuideOpenLocal)}</Button
          >
        </div>
      </div>
    </LocalSetupStage>
  {:else if freshDiscovery || configuring || revisiting || cloudIntent || !selected || selected.syncCheckpoint?.state !== 'synced'}
    <DeviceSetupGuide
      {vault}
      step={2}
      deviceCount={configuring ? 0 : deviceCount}
    >
      <SetupSubProgress
        {vault}
        label={vault.t(I18N_KEYS.FirstRunGuideCloudSync)}
        labels={[
          vault.t(I18N_KEYS.FirstRunGuideCloudStepChoose),
          vault.t(I18N_KEYS.FirstRunGuideCloudStepConnect),
          vault.t(I18N_KEYS.FirstRunGuideNameVault),
        ]}
        current={naming ? 3 : configuring ? 2 : 1}
        testId="cloud-setup-progress"
        pending={connecting || preparing || inventoryBusy}
        navigation={configuring ? cloudBack : pickerBack}
      />
      {#if configuring}
        <GuidedCloudDock
          {vault}
          vaultName={displayedName}
          service={configuring}
          onRetry={retry}
          busy={connecting || (preparing && !naming)}
          error={vault.errorMsg === vault.t(I18N_KEYS.AuthStorageSyncFailed)
            ? vault.t(I18N_KEYS.FirstRunGuideCloudSyncFailed)
            : vault.errorMsg}
          retryLabel={savedForRetry
            ? ''
            : vault.t(I18N_KEYS.FirstRunGuideEditConnection)}
        >
          {#if naming && firstRun.keyring.needsPin}
            <p>{vault.t(I18N_KEYS.WorkspaceSeparatePinNotice)}</p>
            <DeviceProtectionPinForm
              {vault}
              setup
              onboarding
              onSubmit={async (entry: DeviceProtectionPinEntry) => {
                if (!(await firstRun.keyring.prepare(entry)) || !mounted) return
                attempt = connection()
                if (configuring && configuring.brand === SetupCloudBrand.Drive)
                  drive.updateScope(driveScope(attempt))
                await submitName(firstName)
              }}
            />
          {:else if naming}
            <h3 class="mb-3 text-xl font-semibold tracking-tight">
              {vault.t(I18N_KEYS.FirstRunGuideNameVault)}
            </h3>
            <SeparateKeyNotice {vault} />
            <LoginVaultNameForm
              onboarding
              {vault}
              isVerifying={preparing || vault.isVerifying}
              isInitializing={vault.isInitializing}
              initialName={nameDraft
                ? nameDraft.label
                : vault.t(I18N_KEYS.FirstRunGuidePersonalVault)}
              onNameChange={(label: string) => {
                if (naming) nameDraft = { draft: naming.draft, label }
              }}
              submitLabel={vault.t(I18N_KEYS.FirstRunGuideCreateCloudVault)}
              hint={VaultNameHint.Hidden}
              testId="guided-create-cloud-vault"
              onCreate={submitName}
            />
          {/if}
          <div hidden={Boolean(naming)}>
            <AuthStorage
              {vault}
              cloudSetup
              cloudVaultName={displayedName}
              bind:inventoryBusy
              embedded
              hostBack
              syncProviders={vault.syncProviders}
              manualProviderSync={vault.manualProviderSync}
              isVerifying={vault.isVerifying}
              isInitializing={vault.isInitializing}
              addProviderOpen={vault.addProviderOpen}
              loginSetup={vault.loginSetup}
              onReconnect={connect}
              onBeginSetup={(kind: ProviderKind) =>
                vault.beginProviderSetup(kind)}
              onCancelSetup={cancelSetup}
            />
          </div>
        </GuidedCloudDock>
      {:else}
        <div class="cloud-overview" data-testid="setup-cloud-overview">
          <div class="setup-dock-context">
            {#if discovering}
              <h2>{vault.t(I18N_KEYS.FirstRunGuideChooseCloud)}</h2>
              <p class="cloud-purpose">
                {vault.t(I18N_KEYS.FirstRunGuideCloudPurpose)}
              </p>
            {:else}
              <DeviceSetupVaultCopy
                {vault}
                vaultName={displayedName}
                caption={vault.t(I18N_KEYS.FirstRunGuideCloudCaption)}
              />
            {/if}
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
      {#if !discovering && !hasSyncedCloud}
        <p class="local-status" role="status" data-testid="setup-local-status">
          {vault.t(I18N_KEYS.FirstRunGuideLocalStatus)}
        </p>
      {/if}
    </DeviceSetupGuide>
  {:else}
    <AddDeviceFlow
      {vault}
      skipLabel={vault.t(I18N_KEYS.AddDeviceSkipToKeyrings)}
      {vaultName}
      {identityName}
      {deviceCount}
      {selectedCloud}
      preferredMountId={selected.id}
      onBackToCloud={editCloud}
      onBack={skipToKeyrings}
      onOpenSync={editCloud}
      onManageAccounts={leaveForAccounts}
    />
  {/if}
</section>

<style>
  .setup-dock-controls > :global(.device-setup-secondary.open-local) {
    width: 100%;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--setup-dim);
    text-decoration: none;
  }
  .setup-dock-controls > :global(.open-local:hover) {
    border-color: var(--setup-ink);
  }
  .cloud-benefit,
  .local-status {
    color: var(--setup-quiet);
    font-size: 0.875rem;
    line-height: 1.45;
  }
  .local-status {
    width: 100%;
  }
  /* One column, like the other setup steps: the question, then the choices. */
  .cloud-overview {
    width: 100%;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1.25rem;
    margin-top: 0.75rem;
  }
  .cloud-purpose {
    margin-top: 0.35rem;
    color: var(--setup-quiet);
    font-size: 0.875rem;
    line-height: 1.45;
  }
</style>
