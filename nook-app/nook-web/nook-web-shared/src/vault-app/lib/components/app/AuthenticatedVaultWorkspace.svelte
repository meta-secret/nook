<!--
Unified identity and vault workspace. Identities are the hub. A vault page
holds only the vault: its items and imports, with a chip that opens the
identity. Identity management (keys, vaults, devices, sync, settings)
adds its rail. Every page is one framed sheet: a page
band, the scrolling page and the status line.
-->
<script lang="ts">
  import {
    ProviderAddReturns,
    ProviderAddStep,
    type ProviderAddProgress,
  } from '$lib/vault/provider-add-return'
  import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  type SecretAddModeChange = {
    readonly open: boolean
    readonly selection: SecretTypeSelection
  }

  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { onDestroy, tick, untrack, type ComponentProps } from 'svelte'
  import ExtensionConnectConsent from '$lib/components/ExtensionConnectConsent.svelte'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
  import {
    ExtensionConnectIntentKind,
    type ExtensionConnectIntent,
  } from '$lib/app/route-state'
  import { type ExtensionSetupOffer } from '$lib/app/extension-setup'
  import {
    configured_vault_application_supports_extension,
    NookIdentityHealthStage,
    VaultType,
    type NookIdentityHealth,
    ProviderSyncFailureHandling,
    ProviderSyncVisibility,
  } from '$app-wasm'
  import DeviceSetupGuide from '$lib/components/login/DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from '$lib/components/login/DeviceSetupVaultCopy.svelte'
  import {
    DeviceJoinAvailability,
    DeviceJoinReadiness,
  } from '$lib/components/add-device/device-join-mounts'
  import { Button } from '$lib/components/ui/button'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import SecretVault from '$lib/components/SecretVault.svelte'
  import VaultAdmin from '$lib/components/VaultAdmin.svelte'
  import IdentityKeysPage from '$lib/components/identity-control/IdentityKeysPage.svelte'
  import VaultExtensionControl from './VaultExtensionControl.svelte'
  import IdentityPageFrame from '$lib/components/identity-control/IdentityPageFrame.svelte'
  import IdentityOverviewPanel from '$lib/components/identity-control/IdentityOverviewPanel.svelte'
  import BrowserSettingsPanel from '$lib/components/settings/BrowserSettingsPanel.svelte'
  import IdentityDevicesPanel from '$lib/components/identity-control/IdentityDevicesPanel.svelte'
  import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
  import FirstRunConnectStep from '$lib/components/login/FirstRunConnectStep.svelte'
  import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'
  import IdentitiesHub from '$lib/components/identities/IdentitiesHub.svelte'
  import LoginNewVaultPanel from '$lib/components/login/LoginNewVaultPanel.svelte'
  import type {
    IdentitySectionTarget,
    IdentityVaultTarget,
  } from '$lib/components/identities/identity-card-model'
  import { IdentitySwitch } from '$lib/components/identities/identity-switch'
  import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import PageBar from '$lib/components/workspace/PageBar.svelte'
  import {
    ManageNavEntryKind,
    ManageNavLookup,
  } from '$lib/components/workspace/manage-nav'
  import { StatusTag, StatusTone } from '$lib/components/ui/status-tag'
  import { generate_password, SecretType } from '$lib/nook'
  import {
    SecretTypeSelectionKind,
    type SecretTypeSelection,
  } from '$lib/components/secret-form-state'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    ActiveVaultKind,
    LoginSetupKind,
  } from '$lib/vault/state/provider.svelte'
  import {
    FirstRunStage,
    ManageSectionScope,
    WorkspaceSection,
    WorkspaceSectionScope,
    NewIdentityStage,
  } from '$lib/vault/state/ui.svelte'
  import {
    SecretEditorModeKind,
    type SecretEditorMode,
  } from './authenticated-vault-workspace-state'

  type VaultAdminProps = ComponentProps<typeof VaultAdmin>
  type SecretVaultProps = ComponentProps<typeof SecretVault>

  const SUPPORTS_EXTENSION = configured_vault_application_supports_extension()

  let {
    vault,
    extensionSetupState,
    identityHealth,
    onExtensionOpenPanel,
    onSettingsReconnect,
    onEditorOpenChange,
    extensionConnectRequest = { kind: ExtensionConnectIntentKind.Absent },
    onFinishExtensionConnect = () => {},
  }: {
    vault: VaultState
    extensionSetupState: ExtensionSetupOffer
    /** Day-2 health of the identity, assessed by nook-core. */
    identityHealth: NookIdentityHealth
    /** Show the installed extension's side panel. */
    onExtensionOpenPanel: () => void
    onSettingsReconnect: () => void
    onEditorOpenChange: (open: boolean) => void
    /** A browser extension asking to connect: approved beside the current
     * identity's card, on the hub, with no page of its own. */
    extensionConnectRequest?: ExtensionConnectIntent
    onFinishExtensionConnect?: (outcome: ExtensionConsentCloseOutcome) => void
  } = $props()

  const consentPending = $derived(
    extensionConnectRequest.kind === ExtensionConnectIntentKind.Requested,
  )
  // The approval takes the place beside the card: a vault's panel there
  // closes for it.
  $effect(() => {
    if (consentPending) untrack(() => (vault.vaultPanelStoreId = ''))
  })

  const appVersion = '0.1.0'
  let secretsAddOpen = $state(false)
  let secretsAddFormType = $state<SecretEditorMode>({
    kind: SecretEditorModeKind.Closed,
  })
  let secretsEditorResetKey = $state(0)
  /** The page management was entered from; Back returns there. */
  let manageOrigin = $state(WorkspaceSection.Vault)
  let manageOriginRecorded = $state(false)
  /** Where "Add a device" was opened from; the flow returns there. A link
   * straight to the flow returns to the Devices page. */
  const secretsNoteEditorOpen = $derived(
    secretsAddOpen &&
      secretsAddFormType.kind === SecretEditorModeKind.Adding &&
      secretsAddFormType.itemType === SecretType.SecureNote,
  )

  const section = $derived(vault.workspaceSection)
  const scope = $derived(new WorkspaceSectionScope(section).scope)
  const managing = $derived(scope !== ManageSectionScope.None)
  const navEntry = $derived(new ManageNavLookup(section).entry)

  const directory = new IdentityDirectoryLoader(untrack(() => vault))
  $effect(() => {
    void vault.hasManager
    void vault.deviceProtectionStatus
    void vault.localVaults.length
    void directory.reload()
  })
  const identityLabel = $derived(directory.currentLabel)

  const activeStoreId = $derived(
    vault.activeVault.kind === ActiveVaultKind.Open
      ? vault.activeVault.storeId.trim()
      : '',
  )
  const unnamedLabel = $derived(vault.t(I18N_KEYS.LoginVaultPickerUnnamed))
  const vaultLabel = $derived.by(() => {
    for (const entry of vault.localVaults) {
      if (entry.storeId === activeStoreId)
        return entry.display_label(unnamedLabel)
    }
    return vault.t(I18N_KEYS.WorkspaceVaultFallback)
  })

  const simpleVault = $derived(
    vault.vaultArchitecture.vault_type === VaultType.Simple,
  )
  const joinReadiness = $derived.by(() => {
    const request: ConstructorParameters<typeof DeviceJoinReadiness>[0] = {
      providers: vault.syncProviders,
      providersLoaded: vault.providersLoaded,
      replication: vault.vaultArchitecture.replication_type,
    }
    return new DeviceJoinReadiness(request).availability
  })
  let guidedCloud = $state(false)
  let managementOpen = $state(false)
  const needsCloud = $derived(
    joinReadiness === DeviceJoinAvailability.NeedsCloud,
  )
  const setupPending = $derived(
    simpleVault &&
      vault.localVaults.length === 1 &&
      joinReadiness !== DeviceJoinAvailability.Unknown &&
      (needsCloud ||
        identityHealth.stage !== NookIdentityHealthStage.MultiDevice),
  )
  const hubGuide = $derived(
    setupPending && !consentPending && section === WorkspaceSection.Identities,
  )

  const identityName = $derived(
    identityLabel || vault.t(I18N_KEYS.WorkspaceIdentityFallback),
  )
  const barEyebrow = $derived(
    section === WorkspaceSection.Vault
      ? `${identityName} / ${vault.t(I18N_KEYS.WorkspaceVaultEyebrow)}`
      : scope === ManageSectionScope.Vault
        ? `${identityName} / ${vaultLabel}`
        : vault.t(I18N_KEYS.WorkspaceManageIdentity),
  )
  /** Sync opened to add a provider ("Add a sync provider" in Manage): the
   * page is that task, and its Back leaves it. */
  const addingProvider = $derived(
    section === WorkspaceSection.Sync &&
      (vault.addProviderOpen ||
        vault.loginSetup.kind === LoginSetupKind.Active),
  )
  const barTitle = $derived(
    section === WorkspaceSection.Vault
      ? vaultLabel
      : addingProvider
        ? vault.t(I18N_KEYS.SettingsAddSyncProvider)
        : navEntry.kind === ManageNavEntryKind.Listed
          ? vault.t(navEntry.item.labelKey)
          : vaultLabel,
  )

  function setAddMode({ open, selection }: SecretAddModeChange) {
    secretsAddOpen = open
    secretsAddFormType =
      open && selection.kind === SecretTypeSelectionKind.EditingFields
        ? {
            kind: SecretEditorModeKind.Adding,
            itemType: selection.itemType,
          }
        : { kind: SecretEditorModeKind.Closed }
    onEditorOpenChange(open)
  }

  function leaveSecretsEditor() {
    secretsAddOpen = false
    secretsAddFormType = { kind: SecretEditorModeKind.Closed }
    secretsEditorResetKey += 1
    onEditorOpenChange(false)
  }

  function openSection(next: WorkspaceSection): void {
    const nextManaging =
      new WorkspaceSectionScope(next).scope !== ManageSectionScope.None
    // Adding a device is a detour: leaving it keeps the way back the
    // control page had before.
    if (nextManaging && !managing && section !== WorkspaceSection.AddDevice) {
      manageOrigin = section
      manageOriginRecorded = true
    }
    if (next !== WorkspaceSection.Vault) leaveSecretsEditor()
    vault.openSection(next)
  }

  const backDestination = $derived(
    !managing
      ? WorkspaceSection.Identities
      : manageOriginRecorded
        ? manageOrigin
        : scope === ManageSectionScope.Vault
          ? WorkspaceSection.Vault
          : WorkspaceSection.Identities,
  )

  const backLabel = $derived(
    backDestination === WorkspaceSection.Vault
      ? vault.t(I18N_KEYS.WorkspaceBackToVault)
      : vault.t(I18N_KEYS.WorkspaceBackToIdentities),
  )

  /** Back leaves management for the page it was entered from. */
  function goBack(): void {
    vault.providerAddReturn = ProviderAddReturns.STAY
    if (addingProvider) {
      vault.cancelProviderSetup()
      vault.cancelAddProvider()
    }
    leaveManagement()
  }

  function leaveManagement(): void {
    guidedCloud = false
    const destination = backDestination
    manageOriginRecorded = false
    openSection(destination)
  }

  function lockIdentity(): void {
    vault.openSection(WorkspaceSection.Vault)
    vault.lockIdentity()
  }

  /** Recover keyring on the keyrings page. Bringing a keyring in from a
   * provider is the locked page's restore, so the open vault locks and that
   * page continues it beside the cards. */
  function recoverKeyringFromProvider(): void {
    newVaultOpen = false
    vault.keyringRecoveryOpen = true
    vault.lockVault()
  }

  /** One of a vault's own pages from its panel beside the card: another
   * vault of this identity is switched to first. */
  async function manageVault(target: IdentitySectionTarget): Promise<void> {
    if (target.storeId !== activeStoreId)
      await vault.switchToVault(target.storeId)
    openSection(target.section)
  }

  async function openVaultFromCard(storeId: string): Promise<void> {
    // A deep link the lock interrupted resumes once its vault opens.
    const route = vault.unlockReturn.routeFrom(WorkspaceRoute.Identities)
    if (storeId === activeStoreId) {
      if (route === WorkspaceRoute.Vault) openSection(WorkspaceSection.Vault)
      else openRoute(route)
      return
    }
    vault.openSection(WorkspaceSection.Vault)
    await vault.switchToVault(storeId)
  }

  function openRoute(route: WorkspaceRoute): void {
    leaveSecretsEditor()
    const navigation = new WorkspaceLocation(route).navigate()
    if (navigation.isErr()) {
      vault.errorMsg = vault.t(navigation.error.translationKey)
      return
    }
    const routeRequest: Parameters<
      VaultWorkspaceActions['applyWorkspaceRoute']
    >[0] = { route }
    new VaultWorkspaceActions(vault).applyWorkspaceRoute(routeRequest)
  }

  /** "Use identity" on another identity's card: this browser switches to
   * it; the session ends and the locked hub shows it as the current card. */
  function useIdentity(target: IdentityVaultTarget): void {
    void new IdentitySwitch(vault).to(target.identityId)
  }

  function newIdentity(): void {
    vault.newIdentity = NewIdentityStage.Name
  }

  async function focusPageBar(): Promise<void> {
    await tick()
    document
      .querySelector<HTMLElement>('[data-testid="page-bar-back"]')
      ?.focus()
  }

  $effect(() => {
    if (section === WorkspaceSection.Keys) void focusPageBar()
  })

  async function syncAll(): Promise<void> {
    const synchronized = await vault.manualSync()
    if (synchronized.isErr())
      vault.errorMsg = vault.t(synchronized.error.translationKey)
  }

  /** "New vault" on the identity card: the new vault belongs to it. */
  let newVaultOpen = $state(false)
  async function createVaultFromCard(label: string): Promise<void> {
    await vault.createLocalVaultWithDeviceKeys(label)
    if (!vault.errorMsg) newVaultOpen = false
  }

  /** Open the provider picker on the Sync page. Opening the section resets
   * provider setup, so the picker opens after it. */
  function connectCloud(): void {
    addSyncProvider()
    guidedCloud = true
  }

  function addSyncProvider(): void {
    guidedCloud = false
    openSection(WorkspaceSection.Sync)
    vault.providerAddReturn = ProviderAddReturns.back(vault.providers.length)
    vault.beginAddProvider()
  }

  // Adding a provider opened from another page returns there once it adds
  // one; a flow closed without one stays on Sync.
  $effect(() => {
    const progress: ProviderAddProgress = {
      pending: vault.providerAddReturn,
      addOpen: vault.addProviderOpen,
      providers: vault.providers.length,
    }
    untrack(() => {
      switch (ProviderAddReturns.step(progress)) {
        case ProviderAddStep.Wait:
          return
        case ProviderAddStep.ReturnBack:
          vault.providerAddReturn = ProviderAddReturns.STAY
          leaveManagement()
          return
        case ProviderAddStep.Drop:
          vault.providerAddReturn = ProviderAddReturns.STAY
          return
      }
    })
  })

  function finishFirstRun(next: WorkspaceSection): void {
    vault.firstRun = FirstRunStage.Off
    openSection(next)
    // The setup step can be long; the next page opens from its top.
    const pageTop: ScrollToOptions = { top: 0 }
    window.scrollTo(pageTop)
  }

  onDestroy(() => {
    onEditorOpenChange(false)
  })
</script>

{#snippet newVaultPanel()}
  <LoginNewVaultPanel
    {vault}
    isVerifying={vault.isVerifying}
    isInitializing={vault.isInitializing}
    onCreateVault={createVaultFromCard}
    onClose={() => (newVaultOpen = false)}
  />
{/snippet}

{#snippet vaultAdmin()}
  <VaultAdmin
    {vault}
    {section}
    onCreateVault={(label: string) =>
      vault.createLocalVaultWithDeviceKeys(label)}
    cloudSetup={guidedCloud && addingProvider}
    syncProviders={vault.syncProviders}
    manualProviderSync={vault.manualProviderSync}
    isAuthenticated={vault.isAuthenticated}
    isSaving={vault.isSaving}
    isVerifying={vault.isVerifying}
    isInitializing={vault.isInitializing}
    addProviderOpen={vault.addProviderOpen}
    loginSetup={vault.loginSetup}
    onReconnect={onSettingsReconnect}
    onSyncProvider={async (
      id: Parameters<NonNullable<VaultAdminProps['onSyncProvider']>>[0],
    ) => {
      const syncRequest: Parameters<typeof vault.syncProviderById>[0] = {
        providerId: id,
        visibility: ProviderSyncVisibility.Visible,
        failureHandling: ProviderSyncFailureHandling.Capture,
      }
      const outcome = await vault.syncProviderById(syncRequest)
      if (outcome.isErr())
        vault.errorMsg = vault.t(outcome.error.translationKey)
    }}
    onBeginAddProvider={() => vault.beginAddProvider()}
    onCancelAddProvider={() => vault.cancelAddProvider()}
    onBeginSetup={(
      setupRequest: Parameters<VaultAdminProps['onBeginSetup']>[0],
    ) => vault.beginProviderSetup(setupRequest)}
    onCancelSetup={() => vault.cancelProviderSetup()}
    onRemoveProvider={async (
      id: Parameters<NonNullable<VaultAdminProps['onRemoveProvider']>>[0],
    ) => {
      const removed = await vault.removeProvider(id)
      if (removed.isErr())
        vault.errorMsg = vault.t(removed.error.translationKey)
    }}
    onImportBitwarden={(
      importRequest: Parameters<VaultAdminProps['onImportBitwarden']>[0],
    ) => vault.handleBitwardenImport(importRequest)}
    onImportKeePassXc={(
      csv: Parameters<VaultAdminProps['onImportKeePassXc']>[0],
    ) => vault.handleKeePassXcImport(csv)}
    onImportLastPass={(
      csv: Parameters<VaultAdminProps['onImportLastPass']>[0],
    ) => vault.handleLastPassImport(csv)}
    onImportKeeper={(csv: Parameters<VaultAdminProps['onImportKeeper']>[0]) =>
      vault.handleKeeperImport(csv)}
    onImportOnePassword={(
      archive: Parameters<VaultAdminProps['onImportOnePassword']>[0],
    ) => vault.handleOnePasswordImport(archive)}
    onImportApplePasswords={(
      exportBytes: Parameters<VaultAdminProps['onImportApplePasswords']>[0],
    ) => vault.handleApplePasswordsImport(exportBytes)}
    onImportChromePasswords={(
      csv: Parameters<VaultAdminProps['onImportChromePasswords']>[0],
    ) => vault.handleChromePasswordsImport(csv)}
    onImportDashlane={(
      exportBytes: Parameters<VaultAdminProps['onImportDashlane']>[0],
    ) => vault.handleDashlaneImport(exportBytes)}
    onImportGoogleAuthenticator={(
      migrationUris: Parameters<
        VaultAdminProps['onImportGoogleAuthenticator']
      >[0],
    ) => vault.handleGoogleAuthenticatorImport(migrationUris)}
    onImportProtonPass={(
      exportBytes: Parameters<VaultAdminProps['onImportProtonPass']>[0],
    ) => vault.handleProtonPassImport(exportBytes)}
  />
{/snippet}

<!-- The current identity's panel, opened beside its card on the hub:
     actions first, details after. -->
{#snippet hub()}
  <IdentitiesHub
    {vault}
    canAddVault
    busy={vault.isVerifying ||
      vault.isInitializing ||
      vault.identityControl.busy}
    onOpenVault={(storeId: string) => void openVaultFromCard(storeId)}
    onUnlockVault={(storeId: string) => void vault.switchToVault(storeId)}
    {...SUPPORTS_EXTENSION ? { vaultExtension } : {}}
    onNewVault={() => (newVaultOpen = true)}
    onClosePanels={() => (newVaultOpen = false)}
    {...newVaultOpen ? { vaultSetup: newVaultPanel } : {}}
    vaultSetupOpen={newVaultOpen}
    onNewIdentity={newIdentity}
    onRecoverIdentity={recoverKeyringFromProvider}
    onUseIdentity={useIdentity}
    {...hubGuide ? {} : { currentHealth: identityHealth }}
    overview={identityOverview}
    overviewOpen={!consentPending && section === WorkspaceSection.Overview}
    {...consentPending ? { requestPanel: extensionConsent } : {}}
    onManageVault={(target: IdentitySectionTarget) => void manageVault(target)}
    onManageSection={(target: IdentitySectionTarget) => {
      // "Add a sync provider" opens Sync with its form already open.
      if (target.section === WorkspaceSection.Sync) addSyncProvider()
      else openSection(target.section)
    }}
    onLock={lockIdentity}
  />
{/snippet}

{#snippet identityOverview()}
  <IdentityOverviewPanel
    {vault}
    health={identityHealth}
    onOpen={openSection}
    onAddSyncProvider={addSyncProvider}
    onClose={() => openSection(WorkspaceSection.Identities)}
  />
{/snippet}

<!-- One of the identity's pages, opened from its card or its overview. -->
{#snippet quietStatus()}
  <VaultStatusBar
    {vault}
    lastSync={vault.lastSync}
    isSyncing={vault.isSyncActivityVisible}
    successMsg={vault.successMsg}
    errorMsg={vault.errorMsg}
    {appVersion}
    label="Nook"
    showSyncStatus={false}
    showStorageIcon={false}
    variant={VaultStatusBarVariant.Quiet}
    onDismissSuccess={() => vault.dismissSuccess()}
    onDismissError={() => vault.dismissError()}
  />
{/snippet}

{#snippet identityPanel()}
  {#if section === WorkspaceSection.Devices}
    <IdentityDevicesPanel {vault} />
  {:else if section === WorkspaceSection.Keys}
    <IdentityKeysPage {vault} />
  {:else if section === WorkspaceSection.Settings}
    <BrowserSettingsPanel {vault} />
  {:else}
    {@render vaultAdmin()}
  {/if}
{/snippet}

<!-- A browser extension asking to connect, approved beside the card. -->
{#snippet extensionConsent()}
  {#if extensionConnectRequest.kind === ExtensionConnectIntentKind.Requested}
    <ExtensionConnectConsent
      {vault}
      request={extensionConnectRequest.request}
      onClose={onFinishExtensionConnect}
    />
  {/if}
{/snippet}

{#snippet vaultExtension()}
  <VaultExtensionControl
    {vault}
    offer={extensionSetupState}
    onOpenPanel={onExtensionOpenPanel}
  />
{/snippet}

{#if vault.firstRun === FirstRunStage.Connect}
  <FirstRunConnectStep
    {vault}
    onDone={() => finishFirstRun(WorkspaceSection.Identities)}
  />
{:else if consentPending || section === WorkspaceSection.Identities || section === WorkspaceSection.Overview}
  <div
    class="grid min-w-0 grid-cols-1 gap-4"
    data-testid="identities-workspace"
  >
    {#if hubGuide}
      <DeviceSetupGuide
        {vault}
        vaultName={vaultLabel}
        step={needsCloud ? 2 : 3}
      >
        <DeviceSetupVaultCopy
          {vault}
          vaultName={vaultLabel}
          caption={vault.t(
            needsCloud
              ? I18N_KEYS.FirstRunGuideCloudCaption
              : I18N_KEYS.FirstRunGuideDeviceCaption,
          )}
        />
        {#if needsCloud}
          <Button data-testid="setup-connect-cloud" onclick={connectCloud}>
            {vault.t(I18N_KEYS.FirstRunGuideConnectCloud)}
          </Button>
        {:else}
          <Button
            data-testid="setup-add-device"
            onclick={() => openSection(WorkspaceSection.AddDevice)}
          >
            {vault.t(I18N_KEYS.FirstRunGuideAddDevice)}
          </Button>
        {/if}
      </DeviceSetupGuide>
    {/if}
    {#if hubGuide && vault.firstRunVaultName}
      <div class="mx-auto grid w-full max-w-[44rem] gap-2">
        <div class="flex flex-wrap gap-2">
          <Button
            variant="outline"
            data-testid="setup-open-vault"
            onclick={() => openSection(WorkspaceSection.Vault)}
          >
            {vault.t(I18N_KEYS.WorkspaceVaultOpen)} · {vaultLabel}
          </Button>
          <Button
            variant="ghost"
            data-testid="setup-lock-vault"
            onclick={lockIdentity}
          >
            {vault.t(I18N_KEYS.WorkspaceLock)}
          </Button>
        </div>
        <details bind:open={managementOpen}>
          <summary
            class="cursor-pointer py-2 text-sm text-muted-foreground"
            data-testid="setup-manage-vaults"
            >{vault.t(I18N_KEYS.FirstRunGuideManageVaults)}</summary
          >
          {@render hub()}
        </details>
      </div>
    {:else}
      {@render hub()}
    {/if}
    {@render quietStatus()}
  </div>
{:else if addingProvider && guidedCloud}
  <div
    class="mx-auto grid w-full max-w-[44rem] gap-4"
    data-testid="identity-page"
    data-page={section}
  >
    <DeviceSetupGuide {vault} vaultName={vaultLabel} step={2}>
      <div class="grid w-full gap-4">
        <BackButton
          label={vault.t(I18N_KEYS.FirstRunGuideBackToVaults)}
          testId="identity-page-back"
          onBack={goBack}
        />
        {@render identityPanel()}
      </div>
    </DeviceSetupGuide>
    {@render quietStatus()}
  </div>
{:else if scope === ManageSectionScope.Identity}
  <IdentityPageFrame
    identityName={section === WorkspaceSection.Settings ? '' : identityName}
    title={barTitle}
    testId={section}
    {backLabel}
    onBack={goBack}
  >
    {@render identityPanel()}
    {#snippet footer()}
      <VaultStatusBar
        {vault}
        lastSync={vault.lastSync}
        isSyncing={vault.isSyncActivityVisible}
        successMsg={vault.successMsg}
        errorMsg={vault.errorMsg}
        {appVersion}
        onRefresh={syncAll}
        onDismissSuccess={() => vault.dismissSuccess()}
        onDismissError={() => vault.dismissError()}
      />
    {/snippet}
  </IdentityPageFrame>
{:else if section === WorkspaceSection.AddDevice}
  <AddDeviceFlow
    {vault}
    {identityName}
    {...simpleVault ? { vaultName: vaultLabel } : {}}
    onBack={() => openSection(WorkspaceSection.Identities)}
    onOpenSync={addSyncProvider}
    onManageAccounts={() => openSection(WorkspaceSection.Sync)}
  />
{:else}
  <div
    class:authenticated-shell-editor={secretsAddOpen}
    class="authenticated-shell nk-shell -mx-4 -mt-4 w-auto min-w-0 max-w-none sm:mx-0 sm:mt-0 sm:w-full sm:max-w-full [touch-action:pan-y_pinch-zoom]"
    data-testid="authenticated-shell"
    data-section={section}
  >
    <div class="nk-shell-bar min-w-0">
      <PageBar
        {vault}
        band
        eyebrow={barEyebrow}
        title={barTitle}
        testId={section === WorkspaceSection.Vault
          ? 'vault-page-bar'
          : 'manage-page-bar'}
        {backLabel}
        onBack={goBack}
      >
        {#snippet tags()}
          <StatusTag
            tone={StatusTone.Success}
            label={vault.t(I18N_KEYS.WorkspaceStatusUnlocked)}
            title={vault.t(I18N_KEYS.WorkspaceStatusUnlockedTitle)}
            testId="session-status-tag"
          />
        {/snippet}
      </PageBar>
    </div>

    <div
      class="nk-shell-main shell-scroll flex min-h-0 min-w-0 flex-col {secretsNoteEditorOpen
        ? 'overflow-hidden'
        : 'overflow-y-auto'}"
    >
      <div
        class={managing
          ? 'grid min-w-0 grid-cols-1 content-start gap-6 p-4 md:p-6'
          : 'flex min-h-0 flex-1 flex-col'}
      >
        {#if section === WorkspaceSection.Vault}
          <div class="flex min-h-0 flex-1 flex-col p-4 md:p-5">
            {#key secretsEditorResetKey}
              <SecretVault
                {vault}
                isSaving={vault.isSaving}
                editRestriction={vault.editRestriction}
                secrets={vault.secrets}
                onAddModeChange={setAddMode}
                onAddSecret={(
                  secretRequest: Parameters<SecretVaultProps['onAddSecret']>[0],
                ) => vault.handleAddSecret(secretRequest)}
                onReplaceSecret={(
                  secretRequest: Parameters<
                    SecretVaultProps['onReplaceSecret']
                  >[0],
                ) => vault.handleReplaceSecret(secretRequest)}
                onDeleteSecret={(
                  id: Parameters<SecretVaultProps['onDeleteSecret']>[0],
                ) => vault.handleDeleteSecret(id)}
                onGeneratePassword={generate_password}
              />
            {/key}
          </div>
        {:else}
          {@render vaultAdmin()}
        {/if}
      </div>
    </div>

    <div class="nk-shell-status min-w-0 px-3 md:px-5">
      <VaultStatusBar
        {vault}
        lastSync={vault.lastSync}
        isSyncing={vault.isSyncActivityVisible}
        successMsg={vault.successMsg}
        errorMsg={vault.errorMsg}
        {appVersion}
        onRefresh={syncAll}
        onDismissSuccess={() => vault.dismissSuccess()}
        onDismissError={() => vault.dismissError()}
      />
    </div>
  </div>
{/if}
