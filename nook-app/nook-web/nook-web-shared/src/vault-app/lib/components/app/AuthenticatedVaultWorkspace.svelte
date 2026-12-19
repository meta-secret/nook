<!-- Desktop uses the keyring hub and vault pages. On phones the same
     workspace routes open in a vault-first shell with one active task. -->
<script lang="ts">
  import MobileShellChrome from '../mobile-shell/MobileShellChrome.svelte'
  import MobileSync from '../mobile-shell/MobileSync.svelte'
  import MobileKeys from '../mobile-shell/MobileKeys.svelte'
  import MobileMore from '../mobile-shell/MobileMore.svelte'
  import {
    MobileShell, MobileSheet, MobileViewport, MobilePage, MobileTab, MobileLocalPage, tabSection,
    type MobileRouteState, type MobileLocalPageChange, type MobilePageFocus,
  } from '../mobile-shell/mobile-shell.svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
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
  import { onDestroy, tick, untrack, type Snippet, type ComponentProps } from 'svelte'
  import ExtensionConnectConsent from '$lib/components/ExtensionConnectConsent.svelte'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
  import {
    ExtensionConnectIntentKind,
    type ExtensionConnectIntent,
  } from '$lib/app/route-state'
  import { type ExtensionSetupOffer } from '$lib/app/extension-setup'
  import {
    configured_vault_application_supports_extension,
    VaultType,
    type NookKeyringHealth,
    ProviderSyncFailureHandling,
    ProviderSyncVisibility,
    VaultEditDecision,
  } from '$app-wasm'
  import { ArrowLeft, Plus } from '@lucide/svelte'
  import { VaultSections } from '$lib/vault/secret-sections'
  import { Button } from '$lib/components/ui/button'
  import DeviceSetupHub from '$lib/components/login/DeviceSetupHub.svelte'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import SecretVault from '$lib/components/SecretVault.svelte'
  import { SecretAddEntry } from '$lib/components/vault/secret-add-entry.svelte'
  import VaultAdmin from '$lib/components/VaultAdmin.svelte'
  import KeyringKeysPage from '$lib/components/keyring-control/KeyringKeysPage.svelte'
  import VaultExtensionControl from './VaultExtensionControl.svelte'
  import KeyringPageFrame from '$lib/components/keyring-control/KeyringPageFrame.svelte'
  import KeyringOverviewPanel from '$lib/components/keyring-control/KeyringOverviewPanel.svelte'
  import BrowserSettingsPanel from '$lib/components/settings/BrowserSettingsPanel.svelte'
  import KeyringDevicesPanel from '$lib/components/keyring-control/KeyringDevicesPanel.svelte'
  import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
  import FirstRunConnectStep from '$lib/components/login/FirstRunConnectStep.svelte'
  import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'
  import KeyringsHub from '$lib/components/keyrings/KeyringsHub.svelte'
  import LoginNewVaultPanel from '$lib/components/login/LoginNewVaultPanel.svelte'
  import type {
    KeyringSectionTarget,
    KeyringVaultTarget,
  } from '$lib/components/keyrings/keyring-card-model'
  import type { CloudSetupTarget } from '$lib/components/keyrings/protection-step'
  import { KeyringSwitch } from '$lib/components/keyrings/keyring-switch'
  import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
  import KeyringNavigation from '$lib/components/workspace/KeyringNavigation.svelte'
  import PageBar from '$lib/components/workspace/PageBar.svelte'
  import {
    WorkspacePageScope,
    ManagementEntry,
    type ManagementOrigin,
    WorkspaceBack,
    WorkspaceNavigation,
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
    WorkspaceSection,
    NewKeyringStage,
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
    keyringHealth,
    onExtensionOpenPanel,
    onSettingsReconnect,
    onEditorOpenChange,
    extensionConnectRequest = { kind: ExtensionConnectIntentKind.Absent },
    onFinishExtensionConnect = () => {},
  }: {
    vault: VaultState
    extensionSetupState: ExtensionSetupOffer
    /** Day-2 health of the keyring, assessed by nook-core. */
    keyringHealth: NookKeyringHealth
    /** Show the installed extension's side panel. */
    onExtensionOpenPanel: () => void
    onSettingsReconnect: () => void
    onEditorOpenChange: (open: boolean) => void
    /** A browser extension asking to connect: approved beside the current
     * keyring's card, on the hub, with no page of its own. */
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
  // The header's Add opens the secret list's type picker.
  const secretAddEntry = new SecretAddEntry()
  /** Until the list says otherwise the header offers no Add: an empty
   * section leads with its own. */
  let vaultListEmpty = $state(true)
  const vaultAddLabel = $derived(
    vault.t(VaultSections.definition(vault.secretSection).copy.addKey),
  )
  const vaultAddBlocked = $derived(
    vault.editRestriction.decision !== VaultEditDecision.Allowed,
  )
  const vaultAddTitle = $derived.by(() => {
    const restriction = vault.editRestriction
    switch (restriction.decision) {
      case VaultEditDecision.Allowed:
        return {}
      case VaultEditDecision.BlockedSecurityConflict:
      case VaultEditDecision.BlockedByArchitecture:
        return { title: restriction.reason }
    }
  })
  let secretsAddFormType = $state<SecretEditorMode>({
    kind: SecretEditorModeKind.Closed,
  })
  let secretsEditorResetKey = $state(0)
  /** The page management was entered from; Back returns there. */
  let manageOrigin = $state.raw<ManagementOrigin>({ kind: ManagementEntry.Direct })
  const secretsNoteEditorOpen = $derived(
    secretsAddOpen &&
      secretsAddFormType.kind === SecretEditorModeKind.Adding &&
      secretsAddFormType.itemType === SecretType.SecureNote,
  )

  const section = $derived(vault.workspaceSection)
  const workspace = $derived(new WorkspaceNavigation(section))
  const page = $derived(workspace.page)
  const scope = $derived(page.scope)
  const managing = $derived(
    scope === WorkspacePageScope.Keyring || scope === WorkspacePageScope.Vault,
  )

  const directory = new KeyringDirectoryLoader(untrack(() => vault))
  $effect(() => {
    void vault.hasManager
    void vault.deviceProtectionStatus
    void vault.localVaults.length
    void directory.reload()
  })
  const keyringLabel = $derived(directory.currentLabel)

  const activeStoreId = $derived(
    vault.activeVault.kind === ActiveVaultKind.Open
      ? vault.activeVault.storeId.trim()
      : '',
  )
  let importStoreId = $state('')
  const importBackButton = new FormControlFocus<HTMLButtonElement>()
  const importPanelOpen = $derived(Boolean(importStoreId) &&
    vault.isAuthenticated && importStoreId === activeStoreId &&
    importStoreId === vault.vaultPanelStoreId)

  $effect(() => {
    if (importStoreId && !importPanelOpen) importStoreId = ''
  })

  async function closeVaultImport() {
    importStoreId = ''
    await tick()
    document.querySelector<HTMLButtonElement>('[data-testid="vault-panel-import"]')?.focus()
  }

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
  const activeSetupVault = $derived(
    simpleVault &&
      !consentPending &&
      Boolean(activeStoreId) &&
      vault.localVaults.some((entry) => entry.storeId === activeStoreId),
  )
  const singleSetupVault = $derived(activeSetupVault && vault.localVaults.length === 1)
  // Keeping a provider clears the picker query. Finish its invitation step
  // only for the selected vault, until this instance of the guide closes.
  let keptCloudStoreId = $state('')
  const guidedVault = $derived(
    section === WorkspaceSection.Setup &&
      activeSetupVault &&
      (singleSetupVault ||
        keptCloudStoreId === activeStoreId ||
        WorkspaceLocation.current(WorkspaceRoute.Setup).fromKeyring),
  )
  let cloudDockOpen = $state(false)
  // The guide reads signed device membership even when no keyring cards are displayed.
  $effect(() => {
    if (guidedVault) untrack(() => void vault.keyringControl.loadSnapshot())
  })

  const keyringName = $derived(
    keyringLabel || vault.t(I18N_KEYS.WorkspaceIdentityFallback),
  )
  const barEyebrow = $derived.by(() => {
    const breadcrumb: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceScopeBreadcrumb,
      replacements: { identity: keyringName, scope: section === WorkspaceSection.Vault ? vault.t(I18N_KEYS.WorkspaceVaultEyebrow) : vaultLabel },
    }
    return vault.t(breadcrumb)
  })
  /** Sync opened to add a provider ("Add a sync provider" in Manage): the
   * page is that task, and its Back leaves it. */
  const viewport = new MobileViewport()
  const phone = $derived(viewport.compact && Boolean(activeStoreId) && !consentPending &&
    !guidedVault && vault.firstRun !== FirstRunStage.Connect)
  const addingProvider = $derived(
    (section === WorkspaceSection.Sync || (phone && section === WorkspaceSection.Devices)) &&
      (vault.addProviderOpen ||
        vault.loginSetup.kind === LoginSetupKind.Active),
  )
  const barTitle = $derived.by(() => {
    switch (page.scope) {
      case WorkspacePageScope.Main:
      case WorkspacePageScope.Invitation:
        return vaultLabel
      case WorkspacePageScope.Keyring:
      case WorkspacePageScope.Vault:
        switch (addingProvider) {
          case true:
            return vault.t(I18N_KEYS.SettingsAddSyncProvider)
          case false:
            return vault.t(page.titleKey)
        }
    }
  })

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
    if (next === WorkspaceSection.AddDevice && section === WorkspaceSection.Overview)
      return openRoute(WorkspaceLocation.overviewAddDevice)
    switch (new WorkspaceNavigation(next).page.scope) {
      case WorkspacePageScope.Keyring:
      case WorkspacePageScope.Vault:
        manageOrigin = workspace.enteringManagement(manageOrigin)
        break
      case WorkspacePageScope.Main:
      case WorkspacePageScope.Invitation:
        break
    }
    if (next !== WorkspaceSection.Vault) leaveSecretsEditor()
    vault.openSection(next)
  }

  const backDestination = $derived(workspace.back(manageOrigin))

  /** Adding a secret is a step inside the vault: Back returns to its list. */
  const addingSecret = $derived<boolean>(
    secretsAddOpen,
  )

  const backLabel = $derived.by(() => {
    switch (addingSecret) {
      case true:
        return vault.t(WorkspaceBack.VAULT.labelKey)
      case false:
        return vault.t(backDestination.labelKey)
    }
  })

  /** Back leaves management for the page it was entered from. */
  function goBack(): void {
    if (addingSecret) return leaveSecretsEditor()
    vault.providerAddReturn = ProviderAddReturns.STAY
    if (addingProvider) {
      vault.cancelProviderSetup()
      vault.cancelAddProvider()
    }
    leaveManagement()
  }

  function leaveManagement(): void {
    const destination = backDestination.section
    manageOrigin = { kind: ManagementEntry.Direct }
    openSection(destination)
  }

  function lockKeyring(): void {
    vault.openSection(WorkspaceSection.Vault)
    vault.lockKeyring()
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
   * vault of this keyring is switched to first. */
  async function manageVault(target: KeyringSectionTarget): Promise<void> {
    if (target.storeId !== activeStoreId)
      await vault.switchToVault(target.storeId)
    if (
      !vault.isAuthenticated ||
      !activeStoreId ||
      target.storeId !== activeStoreId
    )
      return
    if (target.section === WorkspaceSection.Import) {
      vault.vaultPanelStoreId = target.storeId
      importStoreId = target.storeId
      await tick()
      importBackButton.focus()
      return
    }
    openSection(target.section)
  }

  async function openVaultFromCard(storeId: string): Promise<void> {
    // A deep link the lock interrupted resumes once its vault opens.
    const route = vault.unlockReturn.routeFrom(WorkspaceRoute.Keyrings)
    if (storeId === activeStoreId) {
      if (route === WorkspaceRoute.Vault) openSection(WorkspaceSection.Vault)
      else openRoute(new WorkspaceLocation(route))
      return
    }
    vault.openSection(WorkspaceSection.Vault)
    await vault.switchToVault(storeId)
  }

  function openRoute(location: WorkspaceLocation): void {
    leaveSecretsEditor()
    new VaultWorkspaceActions(vault).openLocation(location)
  }

  /** "Use keyring" on another keyring's card: this browser switches to
   * it; the session ends and the locked hub shows it as the current card. */
  function useKeyring(target: KeyringVaultTarget): void {
    void new KeyringSwitch(vault).to(target.keyringId)
  }

  function newKeyring(): void {
    vault.newKeyring = NewKeyringStage.Name
  }

  let managementPage = $state<HTMLDivElement>()

  let hubPage = $state<HTMLDivElement>()

  async function navigateKeyring(next: WorkspaceSection): Promise<void> {
    openSection(next)
    await tick()
    const scrollOptions: ScrollIntoViewOptions = { block: 'start' }
    managementPage?.scrollIntoView(scrollOptions)
    const destination = next === WorkspaceSection.Overview
      ? hubPage
      : managementPage?.querySelector<HTMLElement>('h1')
    const focusOptions: FocusOptions = { preventScroll: true }
    destination?.focus(focusOptions)
  }

  async function syncAll(): Promise<void> {
    const synchronized = await vault.manualSync()
    if (synchronized.isErr())
      vault.errorMsg = vault.t(synchronized.error.translationKey)
  }

  /** "New vault" on the keyring card: the new vault belongs to it. */
  let newVaultOpen = $state(false)
  async function createVaultFromCard(label: string): Promise<void> {
    await vault.createLocalVaultWithDeviceKeys(label)
    if (!vault.errorMsg) newVaultOpen = false
  }

  /** Open the provider picker on the Sync page. Opening the section resets
   * provider setup, so the picker opens after it. */
  function addSyncProvider(): void {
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

  const shell = new MobileShell()
  const choosing = $derived(phone && shell.sheet !== MobileSheet.Closed)
  const place = $derived.by(() => {
    const route: MobileRouteState = { section, addingSecret: secretsAddOpen, addingProvider }
    return shell.place(route)
  })
  const pushedTitle = $derived.by(() => {
    switch (place.page) {
      case MobilePage.AddSecret: return vaultAddLabel
      case MobilePage.Versions: return vault.t(I18N_KEYS.ReleaseCatalogVersions)
      case MobilePage.Advanced: return vault.t(I18N_KEYS.WorkspaceMobileAdvanced)
      case MobilePage.Import: return vault.t(I18N_KEYS.WorkspaceSectionImport)
      case MobilePage.Vaults: return vault.t(I18N_KEYS.WorkspaceSectionVaults)
      case MobilePage.AddDevice:
      case MobilePage.AddProvider:
      case MobilePage.Root:
      case MobilePage.SecretDetail: return barTitle
    }
  })
  let inviteOrigin = $state(MobileTab.Sync)

  $effect(() => {
    if (!phone) untrack(() => {
      shell.close()
      if (shell.local !== MobileLocalPage.SecretDetail) shell.back()
    })
  })

  $effect(() => {
    const focus: MobilePageFocus = { compact: phone, place }
    shell.focusPage(focus)
  })

  function openTab(tab: MobileTab) {
    shell.leave()
    openSection(tabSection(tab))
  }

  function openInvite() {
    inviteOrigin = place.tab
    openSection(WorkspaceSection.AddDevice)
  }

  function phoneBack() {
    if (place.page === MobilePage.AddSecret) {
      if (secretsAddFormType.kind === SecretEditorModeKind.Adding)
        return secretAddEntry.requestTypePicker()
      return leaveSecretsEditor()
    }
    if (place.page === MobilePage.AddDevice) return openTab(inviteOrigin)
    if (place.page === MobilePage.AddProvider) {
      vault.providerAddReturn = ProviderAddReturns.STAY
      vault.cancelProviderSetup()
      vault.cancelAddProvider()
    }
    if (shell.local !== MobileLocalPage.None) return shell.back()
    openTab(place.tab)
  }

  function reportDetail(open: boolean) {
    const change: MobileLocalPageChange = { page: MobileLocalPage.SecretDetail, open }
    shell.report(change)
  }

  // Route and vault changes end a task. A breakpoint change only replaces
  // chrome, leaving the mounted editor and its unsaved draft intact.
  $effect(() => {
    void section
    void activeStoreId
    return () => {
      shell.leave()
      if (secretsAddOpen) leaveSecretsEditor()
    }
  })

  onDestroy(() => {
    onEditorOpenChange(false)
  })
</script>

{#snippet newVaultPanel(utilities?: Snippet)}
  {#if utilities}<div class="mx-auto mb-2 w-full max-w-[var(--setup-max-width)]">{@render utilities()}</div>{/if}
  <LoginNewVaultPanel
    {vault}
    isVerifying={vault.isVerifying}
    isInitializing={vault.isInitializing}
    onCreateVault={createVaultFromCard}
    onClose={() => (newVaultOpen = false)}
  />
{/snippet}

{#snippet vaultAdmin(adminSection: WorkspaceSection = section, vaultBack?: Snippet)}
  <VaultAdmin
    {phone}
    {...vaultBack ? { vaultBack } : {}}
    {vault}
    section={adminSection}
    onCreateVault={(label: string) =>
      vault.createLocalVaultWithDeviceKeys(label)}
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
      request: Parameters<VaultAdminProps['onImportKeePassXc']>[0],
    ) => vault.handleKeePassXcImport(request)}
    onImportLastPass={(
      csv: Parameters<VaultAdminProps['onImportLastPass']>[0],
    ) => vault.handleLastPassImport(csv)}
    onImportKeeper={(
      request: Parameters<VaultAdminProps['onImportKeeper']>[0],
    ) => vault.handleKeeperImport(request)}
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
      request: Parameters<VaultAdminProps['onImportProtonPass']>[0],
    ) => vault.handleProtonPassImport(request)}
  />
{/snippet}

<!-- The current keyring's panel, opened beside its card on the hub:
     actions first, details after. -->
{#snippet vaultBack()}
    <Button variant="plain" {@attach importBackButton.attach} class="mb-3 inline-flex min-h-11 max-w-full items-center gap-2 justify-self-start text-sm text-muted-foreground hover:text-foreground"
      data-testid="dashboard-import-back" onclick={closeVaultImport}>
      <ArrowLeft class="size-4 shrink-0" aria-hidden="true" />
      <span class="truncate">{vaultLabel}</span>
    </Button>
{/snippet}

{#snippet vaultImport()}
  <div class="grid min-w-0 gap-3" data-testid="dashboard-vault-import">
    {@render vaultAdmin(WorkspaceSection.Import, vaultBack)}
  </div>
{/snippet}

{#snippet hub()}
  <KeyringsHub
    {vault}
    canAddVault
    {...importPanelOpen ? { vaultImport } : {}}
    busy={vault.isVerifying ||
      vault.isInitializing ||
      vault.keyringControl.busy}
    onOpenVault={(storeId: string) => void openVaultFromCard(storeId)}
    onUnlockVault={(storeId: string) => void vault.switchToVault(storeId)}
    {...SUPPORTS_EXTENSION ? { vaultExtension } : {}}
    onNewVault={() => (newVaultOpen = true)}
    onClosePanels={() => { newVaultOpen = false; importStoreId = '' }}
    {...newVaultOpen ? { vaultSetup: newVaultPanel } : {}}
    vaultSetupOpen={newVaultOpen}
    onNewKeyring={newKeyring}
    onRecoverKeyring={recoverKeyringFromProvider}
    onUseKeyring={useKeyring}
    currentHealth={keyringHealth}
    {...activeSetupVault
      ? { onSetupCloud: ({ location }: CloudSetupTarget) => openRoute(location) }
      : {}}
    overview={keyringOverview}
    overviewOpen={!consentPending && section === WorkspaceSection.Overview}
    {...consentPending ? { requestPanel: extensionConsent } : {}}
    onManageVault={(target: KeyringSectionTarget) => void manageVault(target)}
    onManageSection={(target: KeyringSectionTarget) => {
      // "Add a sync provider" opens Sync with its form already open.
      if (target.section === WorkspaceSection.Sync) addSyncProvider()
      else openSection(target.section)
    }}
    onLock={lockKeyring}
  />
{/snippet}

{#snippet keyringOverview(storeId: string)}
  <KeyringOverviewPanel
    {vault}
    health={keyringHealth}
    onOpen={openSection}
    onAddSyncProvider={addSyncProvider}
    {...activeSetupVault && activeStoreId === storeId
      ? { onSetupCloud: () => openRoute(WorkspaceLocation.overviewCloudSetup) }
      : {}}
    onClose={() => openSection(WorkspaceSection.Keyrings)}
  />
{/snippet}

<!-- One of the keyring's pages, opened from its card or its overview. -->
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

{#snippet keyringPanel()}
  {#if section === WorkspaceSection.Devices}
    <KeyringDevicesPanel {vault} />
  {:else if section === WorkspaceSection.Keys}
    <KeyringKeysPage {vault} />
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

{#if phone}
  <MobileShellChrome
    {vault} {shell} {place} {keyringName} vaultName={vaultLabel}
    health={keyringHealth}
    pageTitle={pushedTitle}
    backLabel={vault.t(I18N_KEYS.CommonBack)}
    listEmpty={vaultListEmpty}
    addLabel={vaultAddLabel}
    addBlockedReason={'title' in vaultAddTitle ? vaultAddTitle.title : ''}
    onOpenTab={openTab}
    onBack={phoneBack}
    onLock={lockKeyring}
    onAddSecret={() => secretAddEntry.request()}
    onImport={() => openSection(WorkspaceSection.Import)}
    onNewKeyring={newKeyring}
    onJoinKeyring={recoverKeyringFromProvider}
    onManageVaults={() => openSection(WorkspaceSection.Vaults)}
  />
{/if}

{#if vault.firstRun === FirstRunStage.Connect}
  <FirstRunConnectStep
    {vault}
    onDone={() => finishFirstRun(WorkspaceSection.Keyrings)}
  />
{:else if guidedVault}
  <div class="grid min-w-0 grid-cols-1 gap-4" data-testid="setup-workspace">
    {#if vault.providersLoaded}
      {#key activeStoreId}
        <DeviceSetupHub
          {vault}
          vaultName={vaultLabel}
          {keyringName}
          onOpenVault={() => openSection(WorkspaceSection.Vault)}
          onManageAccounts={() => openSection(WorkspaceSection.Sync)}
          onCloudKeptChange={(kept: boolean) => {
            keptCloudStoreId = kept ? activeStoreId : ''
          }}
          onCloudDockChange={(open: boolean) => {
            cloudDockOpen = open
          }}
        />
      {/key}
    {:else}
      <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
    {/if}
    {#if !cloudDockOpen}{@render quietStatus()}{/if}
  </div>
{:else if phone && place.tab !== MobileTab.Secrets}
  <div inert={choosing} hidden={choosing} class="nk-phone-surface flex min-w-0 flex-col" data-testid="mobile-shell-body" data-tab={place.tab} data-page={place.page}>
    {#if place.page === MobilePage.AddDevice}
      <AddDeviceFlow {vault} {keyringName}
        {...simpleVault ? { vaultName: vaultLabel } : {}}
        {...activeStoreId ? { onOpenVault: () => openTab(MobileTab.Secrets) } : {}}
        backLabel={vault.t(I18N_KEYS.CommonBack)} onBack={phoneBack}
        onOpenSync={addSyncProvider} onManageAccounts={() => openTab(MobileTab.Sync)} />
    {:else if place.tab === MobileTab.Sync}
      <MobileSync {vault} {place} health={keyringHealth} {keyringName} onAddDevice={openInvite}>
        {#snippet providers()}{@render vaultAdmin(WorkspaceSection.Sync)}{/snippet}
      </MobileSync>
    {:else if place.tab === MobileTab.Keys}
      <MobileKeys {vault} {keyringName} onAddDevice={openInvite} />
    {:else if place.tab === MobileTab.More}
      <MobileMore {vault} {shell} {place} />
    {/if}
  </div>
{:else if consentPending || (!phone && !secretsAddOpen && (section === WorkspaceSection.Keyrings || section === WorkspaceSection.Overview || section === WorkspaceSection.Setup || scope === WorkspacePageScope.Keyring))}
  {@const navigation = !consentPending && !addingProvider && !newVaultOpen && !importPanelOpen &&
    (section === WorkspaceSection.Overview || scope === WorkspacePageScope.Keyring)}
  <div class:nk-keyring-workspace={navigation}>
    <div class="min-w-0" bind:this={managementPage}>
      {#if consentPending || scope !== WorkspacePageScope.Keyring}
        <div
          class="grid min-w-0 grid-cols-1 gap-4"
          data-testid="keyrings-workspace"
          bind:this={hubPage}
          {...navigation ? {
            role: 'region',
            'aria-label': vault.t(I18N_KEYS.WorkspaceSectionOverview),
            tabindex: -1,
          } : {}}
        >
          {@render hub()}
          {@render quietStatus()}
        </div>
      {:else}
        <KeyringPageFrame
          keyringName={section === WorkspaceSection.Settings ? '' : keyringName}
          title={barTitle}
          testId={section}
          {backLabel}
          onBack={goBack}
        >
          {@render keyringPanel()}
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
        </KeyringPageFrame>
      {/if}
    </div>
    {#if navigation}
      <KeyringNavigation {vault} health={keyringHealth} onOpen={navigateKeyring} />
    {/if}
  </div>
{:else if section === WorkspaceSection.AddDevice}
  <AddDeviceFlow
    {vault}
    {keyringName}
    {...simpleVault ? { vaultName: vaultLabel } : {}}
    {...activeStoreId ? { onOpenVault: () => openSection(WorkspaceSection.Vault) } : {}}
    {backLabel}
    onBack={() => openSection(backDestination.section)}
    onOpenSync={addSyncProvider}
    onManageAccounts={() => openSection(WorkspaceSection.Sync)}
  />
{:else}
  <div
    inert={choosing} hidden={choosing}
    class:authenticated-shell-import={section === WorkspaceSection.Import}
    class:authenticated-shell-editor={secretsAddOpen}
    class="authenticated-shell nk-shell [touch-action:pan-y_pinch-zoom] {phone ? 'nk-phone-surface' : '-mx-4 -mt-4 w-auto min-w-0 max-w-none sm:mt-0 sm:w-full'} {section === WorkspaceSection.Import ? 'sm:mx-auto sm:max-w-[45rem]' : 'sm:mx-0 sm:max-w-full'}"
    data-testid="authenticated-shell"
    data-section={section}
  >
    {#if !phone}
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
          {#snippet actions()}
            {#if section === WorkspaceSection.Vault && !secretsAddOpen && !vaultListEmpty}
              <!-- The vault's lead: adding to the open section. -->
              <Button
                type="button"
                class="min-h-11"
                data-testid="add-secret-btn"
                disabled={vaultAddBlocked}
                {...vaultAddTitle}
                onclick={() => secretAddEntry.request()}
              >
                <Plus class="size-4" aria-hidden="true" />
                {vaultAddLabel}
              </Button>
            {/if}
          {/snippet}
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
    {/if}

    <div
      data-testid={phone ? 'mobile-shell-body' : 'workspace-body'}
      data-tab={place.tab}
      data-page={place.page}
      class="nk-shell-main shell-scroll flex min-h-0 min-w-0 flex-col {secretsNoteEditorOpen
        ? 'overflow-hidden'
        : 'overflow-y-auto'}"
    >
      <div
        class={managing
          ? 'grid min-w-0 grid-cols-1 content-start gap-6 p-4 md:p-6'
          : 'flex min-h-0 flex-1 flex-col'}
      >
        {#if section !== WorkspaceSection.Import}
          <div class="flex min-h-0 flex-1 flex-col px-4 pt-2 pb-4 md:px-5 md:pt-3 md:pb-5">
            {#key activeStoreId + ":" + secretsEditorResetKey}
              <SecretVault
                onDetailChange={reportDetail}
                addEntry={secretAddEntry}
                onListEmptyChange={(empty: boolean) => (vaultListEmpty = empty)}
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
                onImport={() => openSection(WorkspaceSection.Import)}
              />
            {/key}
          </div>
        {:else}
          {@render vaultAdmin()}
        {/if}
      </div>
    </div>

    {#if !phone}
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
    {/if}
  </div>
{/if}
