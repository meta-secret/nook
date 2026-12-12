<script lang="ts">
  import { WorkspacePath, WorkspaceRoute, WorkspaceRouteLookupKind } from '$lib/app/workspace-route'
  import type {
    IdentitySectionTarget,
    IdentityVaultTarget,
  } from '$lib/components/identities/identity-card-model'
  import type { SentinelActionResult } from '$lib/vault/sentinel-genesis'
  import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { RefreshCw, ShieldCheck } from '@lucide/svelte'
  import {
    SetupDraftForm,
    SetupDraftViews,
  } from '$lib/components/setup-draft-view'
  import GuidedBackupBack from '$lib/components/login/GuidedBackupBack.svelte'
  import { onDestroy, onMount, tick, untrack, type Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import LoginAccessHeading from '$lib/components/login/LoginAccessHeading.svelte'
  import {
    GuidedBackupStep,
    LoginAccessKind,
    LoginSetupPurpose,
    type GuidedBackup,
    type LoginAccess,
  } from '$lib/components/login/login-access'
  import ReceiverSetupGuide from '$lib/components/join/ReceiverSetupGuide.svelte'
  import { ReceiverStage } from '$lib/components/join/receiver-stage'
  import FirstRunStorageStep from '$lib/components/login/FirstRunStorageStep.svelte'
  import LocalSetupStage from '$lib/components/login/LocalSetupStage.svelte'
  import { LocalSetupStep } from '$lib/components/login/local-setup-step'
  import DeviceSetupVaultCopy from '$lib/components/login/DeviceSetupVaultCopy.svelte'
  import GuidedDeviceUnlock from '$lib/components/login/GuidedDeviceUnlock.svelte'
  import { IdentityDirectoryLoader } from '$lib/components/identities/identity-directory-loader.svelte'
  import { IdentityDirectoryLoadKind } from '$lib/components/devices-access/identity-directory-view'
  import IdentitiesHub from '$lib/components/identities/IdentitiesHub.svelte'
  import ExtensionRequestPanel from '$lib/components/identities/ExtensionRequestPanel.svelte'
  import ExtensionConnectConsent from '$lib/components/ExtensionConnectConsent.svelte'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
  import type { IdentityCardView } from '$lib/components/identities/identity-card-model'
  import {
    ExtensionConnectIntentKind,
    type ExtensionConnectIntent,
  } from '$lib/app/route-state'
  import {
    DeviceProtectionStatus,
    type NookIdentityHealth,
    type StartSentinelGenesisArgs,
  } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type { ProviderKind } from '$lib/auth/providers'
  import { VaultWorkspaceActions, WorkspaceSectionRoute } from '$lib/vault/ui'
  import { ProviderConnectionActions } from '$lib/vault/provider-connection'
  import { FirstRunActions, ProviderFolderBinding, type BackupRestore, type RecoveredBackup } from '$lib/vault/first-run'
  import { IdentityPages } from '$lib/vault/identity-pages'
  import ProviderSetupFields from '$lib/components/ProviderSetupFields.svelte'
  import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
  import GitHubProviderSetupWizard from '$lib/components/GitHubProviderSetupWizard.svelte'
  import LocalFolderProviderSetupWizard from '$lib/components/LocalFolderProviderSetupWizard.svelte'
  import S3ProviderSetupWizard from '$lib/components/S3ProviderSetupWizard.svelte'
  import {
    GuidedSetupCatalog,
    LoginVaultEntryKind,
    type LoginVaultEntry,
  } from '$lib/components/login/login-unlock-state'
  import { focusAfterRender } from '$lib/components/login/focus-after-render'
  import LoginCreateVaultChooser from '$lib/components/login/LoginCreateVaultChooser.svelte'
  import { SentinelGenesisChooserBinding } from '$lib/components/login/sentinel-genesis-chooser-handlers'
  import LoginVaultPicker from '$lib/components/login/LoginVaultPicker.svelte'
  import LoginNewVaultPanel from '$lib/components/login/LoginNewVaultPanel.svelte'
  import LoginProviderManagement from '$lib/components/login/LoginProviderManagement.svelte'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import {
    FirstRunStage,
    NewIdentityStage,
    WorkspaceSection,
  } from '$lib/vault/state/ui.svelte'
  import type { CloudSetupTarget } from '$lib/components/identities/protection-step'
  import CardPinUnlock from '$lib/components/identities/CardPinUnlock.svelte'
  import {
    PinPromptKind,
    UnlockPageKind,
    unlockLocation,
    type PinPrompt,
    type UnlockDestination,
    type UnlockPage,
  } from '$lib/components/identities/card-unlock'
  import { LockedIdentitySwitch } from '$lib/components/identities/identity-switch'
  import { DeviceProtectionActions } from '$lib/vault/device-protection.svelte'
  import { deviceKeySetupNeeded } from '$lib/vault/device-key-unlock'
  import SentinelCeremonyPanel from '$lib/components/login/SentinelCeremonyPanel.svelte'
  import { SentinelCeremonyVisibility } from '$lib/vault/sentinel-unlock'
  import {
    SentinelLoginPresentationReader,
    SentinelLoginPresentationKind,
  } from '$lib/vault/sentinel-login-presentation.svelte'
  import RemoteVaultChoice from '$lib/components/login/RemoteVaultChoice.svelte'
  import {
    ProviderSetupName,
    type ProviderSetupNameRequest,
  } from '$lib/components/provider-setup-name'
  import { SentinelGenesisPhase, VaultApplication } from '$app-wasm'
  import {
    ActiveVaultKind,
    LoginSetupKind,
    LoginVaultSelectionKind,
    type LoginSetup,
  } from '$lib/vault/state/provider.svelte'

  let {
    vault,
    appKind,
    setupRoute = false,
    onLockScreen,
    loginSetup,
    isVerifying,
    isInitializing,
    addProviderOpen = false,
    onUnlock,
    onUnlockOnCard,
    identityHealth,
    onCancelAddProvider,
    onBeginSetup,
    onCancelSetup,
    onUseEnrollmentCode,
    onSentinelUnlocked,
    onCreateDeviceVault,
    onStartSentinelGenesis,
    onCreateSentinelGenesisPublicKeyAnnouncement,
    onCreateSentinelGenesisParticipantResponse,
    prefillEnrollmentCode = '',
    returning = $bindable(false),
    enrollmentFromUrlPending = false,
    deviceAuthorizationPending = false,
    sentinelInvitationRequest = '',
    sentinelParticipantResponsePending = false,
    sentinelParticipantResponse = '',
    sentinelOnboardingPackage = '',
    extensionConnectRequest = { kind: ExtensionConnectIntentKind.Absent },
    onFinishExtensionConnect = () => {},
    onAcceptSentinelOnboardingPackage,
  }: {
    vault: VaultState
    appKind: VaultApplication
    setupRoute?: boolean
    onLockScreen?: (visible: boolean) => void
    loginSetup: LoginSetup
    isVerifying: boolean
    isInitializing: boolean
    addProviderOpen?: boolean
    onUnlock: () => void | Promise<void>
    /** Unlock the selected vault from its identity card: this browser's key
     * unlocks on the card, never in the page-level sheet. */
    onUnlockOnCard: () => void | Promise<void>
    /** How the identity is protected; its unlocked card offers the
     * checklist before any vault is open. */
    identityHealth?: NookIdentityHealth
    onCancelAddProvider?: () => void
    onBeginSetup: (kind: ProviderKind) => void
    onCancelSetup: () => void
    onUseEnrollmentCode?: (args: EnrollmentCodeUnlock) => void | Promise<void>
    onSentinelUnlocked?: () => void | Promise<void>
    onCreateDeviceVault: (label: string) => void | Promise<void>
    onStartSentinelGenesis: (args: StartSentinelGenesisArgs) => Promise<boolean>
    onCreateSentinelGenesisPublicKeyAnnouncement?: () => Promise<
      SentinelActionResult<string>
    >
    onCreateSentinelGenesisParticipantResponse?: (
      requestPayload: string,
    ) => Promise<SentinelActionResult<string>>
    prefillEnrollmentCode?: string
    returning?: boolean
    enrollmentFromUrlPending?: boolean
    deviceAuthorizationPending?: boolean
    sentinelInvitationRequest?: string
    sentinelParticipantResponsePending?: boolean
    sentinelParticipantResponse?: string
    sentinelOnboardingPackage?: string
    /** A browser extension asking to join a keyring: its request sits
     * beside the current identity's card. */
    extensionConnectRequest?: ExtensionConnectIntent
    /** The connection was approved or declined from the card. */
    onFinishExtensionConnect?: (outcome: ExtensionConsentCloseOutcome) => void
    onAcceptSentinelOnboardingPackage?: (
      packageJson: string,
    ) => void | Promise<void>
  } = $props()

  const sentinelGenesisHandlers = $derived.by(() => {
    const bindingRequest: ConstructorParameters<
      typeof SentinelGenesisChooserBinding
    >[0] = {
      vault,
      ...(onCreateSentinelGenesisParticipantResponse
        ? { onCreateSentinelGenesisParticipantResponse }
        : {}),
      ...(onCreateSentinelGenesisPublicKeyAnnouncement
        ? { onCreateSentinelGenesisPublicKeyAnnouncement }
        : {}),
    }
    return new SentinelGenesisChooserBinding(bindingRequest).handlers()
  })

  let newVaultOpen = $state(false)
  let backupStep = $state.raw<GuidedBackup>({ kind: GuidedBackupStep.Inactive })
  const guidedBackup = $derived(backupStep.kind !== GuidedBackupStep.Inactive)
  const backupRestore = $derived<BackupRestore | false>(
    backupStep.kind === GuidedBackupStep.Restore && backupStep.restore,
  )
  let backupConnecting = $state(false)

  function endBackup(): void {
    backupStep = { kind: GuidedBackupStep.Inactive }
  }

  onDestroy(endBackup)

  function beginWelcomeRecovery(): void {
    switch (returning) {
      case true:
        backupStep = { kind: GuidedBackupStep.ChooseProvider }
        break
      case false:
        endBackup()
    }
    recoverKeyring()
  }

  function leaveBackupProvider(): void {
    backupStep = { kind: GuidedBackupStep.ChooseProvider }
    onCancelSetup()
    void focusAfterRender('login-access-heading')
  }

  function leaveRecovery(): void {
    endBackup()
    vault.cancelKeyringRecovery()
    vault.keyringRecoveryOpen = false
    if (returning) void focusAfterRender('welcome-backup-route')
  }

  function pickRecoveryProvider(cloud: ProviderKind): void {
    if (guidedBackup) {
      const restore: BackupRestore = (backup) => {
        const selection: RecoveredBackup = {
          binding: cloud.type === 'oauth-file' ? ProviderFolderBinding.DriveFolder : ProviderFolderBinding.Named,
          cloud,
          identityId: backup.identityId,
          current: () => backup.current() && backupStep.kind === GuidedBackupStep.Restore &&
            backupStep.restore === restore && vault.keyringRecoveryOpen,
        }
        return new FirstRunActions(vault).connectRecoveredKeyring(selection)
      }
      backupStep = { kind: GuidedBackupStep.Restore, restore }
    }
    onBeginSetup(cloud)
    if (guidedBackup) void focusAfterRender('backup-service-heading')
  }

  /** Close what is open beside the card (New vault, keyring recovery,
   * provider setup) when another panel opens there. */
  function closeSidePanels(): void {
    pinPrompt = { kind: PinPromptKind.Closed }
    newVaultOpen = false
    endBackup()
    if (vault.keyringRecoveryOpen) {
      vault.cancelKeyringRecovery()
      vault.keyringRecoveryOpen = false
    }
    if (addProviderOpen) onCancelAddProvider?.()
    if (showSetup) onCancelSetup()
  }

  /** Select the vault a card row names, closing any open setup panel. */
  async function openVaultFromCard(storeId: string): Promise<void> {
    closeSidePanels()
    await vault.chooseLoginVault(storeId)
  }

  // Recover keyring started from the unlocked workspace locked the
  // identity to continue here.
  onMount(() => {
    if (vault.keyringRecoveryOpen && !vault.keyringRecoveryActive)
      vault.beginKeyringRecovery()
  })

  /** Opening a locked vault's row selects that vault without unlocking it. */
  async function selectVault(storeId: string): Promise<void> {
    if (selectedCardStoreId === storeId) return
    await openVaultFromCard(storeId)
  }

  /** "New vault" on the identity card creates a vault here. */
  function openNewVault(): void {
    newVaultOpen = true
  }

  /** Recover a keyring kept on a sync provider: the restore page lists the
   * provider's keyrings beside the cards. */
  function recoverKeyring(): void {
    newVaultOpen = false
    vault.beginKeyringRecovery()
    vault.keyringRecoveryOpen = true
    if (returning) void focusAfterRender('login-access-heading')
  }

  /** A page chosen from Manage on a locked card: unlock, then open it. An
   * identity with no vault to open shows its pages without one. */
  const identityPages = new IdentityPages(untrack(() => vault))
  function manageSection(target: IdentitySectionTarget): void {
    if (!target.storeId) return identityPages.manage(target.section)
    const destination: UnlockDestination = {
      storeId: target.storeId,
      page: target.section === WorkspaceSection.Import
        ? { kind: UnlockPageKind.KeyringImport }
        : {
            kind: UnlockPageKind.Route,
            route: new WorkspaceSectionRoute(target.section).route,
          },
    }
    void unlockTo(destination)
  }

  let pinPrompt = $state<PinPrompt>({ kind: PinPromptKind.Closed })
  const pinProtected = $derived(
    vault.deviceProtectionStatus === DeviceProtectionStatus.Pin,
  )
  /** This browser has no protected key to unlock yet: it is set up first. */
  const setupNeeded = $derived(
    deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )

  /** Unlock on a locked card unlocks the identity, and no vault is opened:
   * a vault opens from its row. */
  async function unlockIdentity(): Promise<void> {
    if (vault.deviceProtectionReady || isVerifying) return
    if (pinProtected) {
      pinPrompt = { kind: PinPromptKind.Identity }
      void focusAfterRender('card-pin-input')
      return
    }
    const identityOnly: Parameters<
      DeviceProtectionActions['unlockDeviceProtection']
    >[0] = { initializeSession: false }
    await new DeviceProtectionActions(vault).unlockDeviceProtection(
      identityOnly,
    )
    await loadUnlockedIdentityProviders()
  }

  const identitySwitch = new LockedIdentitySwitch(untrack(() => vault))
  const loadUnlockedIdentityProviders = () =>
    identitySwitch.loadProvidersOnceUnlocked()

  async function unlockWithPin(pin: string): Promise<void> {
    const prompt = pinPrompt
    const pinRequest: Parameters<
      DeviceProtectionActions['unlockPinDeviceProtection']
    >[0] = { pin, initializeSession: false }
    await new DeviceProtectionActions(vault).unlockPinDeviceProtection(
      pinRequest,
    )
    if (!vault.deviceProtectionReady) return
    pinPrompt = { kind: PinPromptKind.Closed }
    await loadUnlockedIdentityProviders()
    if (prompt.kind === PinPromptKind.FirstVault && confirmedFirstVault)
      vault.firstRun = FirstRunStage.Vault
    if (prompt.kind === PinPromptKind.Vault) {
      await openSelectedVault(prompt.destination)
    }
  }

  /** Lock on a card whose identity is unlocked without an open vault. */
  const lockIdentity = (): void => vault.lockIdentityKey()

  /** A vault row on a locked card unlocks that vault. Locking keeps the
   * page the URL names, so a management page resumes; otherwise the vault
   * opens. */
  function unlockVault(storeId: string): void {
    const current = new WorkspacePath(window.location.pathname).route
    const page: UnlockPage =
      current.kind === WorkspaceRouteLookupKind.Unknown
        ? { kind: UnlockPageKind.Stay }
        : {
            kind: UnlockPageKind.Route,
            route: vault.unlockReturn.routeFrom(current.route),
          }
    const destination: UnlockDestination = { storeId, page }
    void unlockTo(destination)
  }

  /** Unlock from a vault's panel: stay on the identities page, where the
   * panel then offers Open vault and the vault's own pages. */
  function unlockVaultInPlace(storeId: string): void {
    const current = new WorkspacePath(window.location.pathname).route
    if (current.kind === WorkspaceRouteLookupKind.Unknown)
      vault.unlockReturn.forget()
    else vault.unlockReturn.remember(current.route)
    const page: UnlockPage =
      current.kind === WorkspaceRouteLookupKind.Unknown
        ? { kind: UnlockPageKind.Stay }
        : {
            kind: UnlockPageKind.Route,
            route:
              current.route === WorkspaceRoute.Setup
                ? WorkspaceRoute.Setup
                : WorkspaceRoute.Identities,
          }
    const destination: UnlockDestination = { storeId, page }
    void unlockTo(destination)
  }

  /** Unlock a vault right away, as its Unlock button would, and open the
   * workspace on `route` once it is unlocked. */
  async function unlockTo(destination: UnlockDestination): Promise<void> {
    // A new attempt replaces the last failure shown on the card.
    vault.errorMsg = ''
    if (destination.page.kind !== UnlockPageKind.Stay) {
      const location = unlockLocation(destination.page)
      const selectBeforeUnlock =
        destination.page.kind === UnlockPageKind.KeyringCloud ||
        (location.route === WorkspaceRoute.Import && vault.deviceProtectionReady)
      if (
        selectBeforeUnlock &&
        !(await identityPages.selectCardVault(destination.storeId))
      ) return
      const navigation = location.navigate()
      if (navigation.isErr()) {
        vault.errorMsg = vault.t(navigation.error.translationKey)
        return
      }
      const routeRequest: Parameters<
        VaultWorkspaceActions['applyWorkspaceRoute']
      >[0] = { route: location.route }
      new VaultWorkspaceActions(vault).applyWorkspaceRoute(routeRequest)
      if (selectBeforeUnlock) return onUnlockOnCard()
    }
    if (!vault.deviceProtectionReady && !setupNeeded) {
      if (pinProtected) {
        pinPrompt = { kind: PinPromptKind.Vault, destination }
        return
      }
      if (destination.storeId !== selectedCardStoreId) {
        await unlockIdentity()
        if (!vault.deviceProtectionReady) return
      }
    }
    await openSelectedVault(destination)
  }

  /** With the identity unlocked, select the destination's vault and open it. */
  async function openSelectedVault(
    destination: UnlockDestination,
  ): Promise<void> {
    if (destination.storeId !== selectedCardStoreId) {
      await openVaultFromCard(destination.storeId)
      await tick()
    }
    if (vault.errorMsg || isVerifying) return
    await onUnlockOnCard()
  }

  async function resumeLocalSetup(): Promise<void> {
    if (isVerifying) return
    if (!vault.deviceProtectionReady) {
      if (pinProtected) {
        pinPrompt = { kind: PinPromptKind.FirstVault }
        return
      }
      await unlockIdentity()
    }
    if (confirmedFirstVault) vault.firstRun = FirstRunStage.Vault
  }

  function newIdentity(): void {
    vault.newIdentity = NewIdentityStage.Name
  }

  /** Identity cards carry the vaults; the storage sheet then opens only
   * when asked for (New vault, Add provider). */
  let identityCardsShown = $state(false)
  const showSetup = $derived(loginSetup.kind === LoginSetupKind.Active)
  const storageOpen = $derived(showSetup || addProviderOpen || vault.keyringRecoveryOpen)
  /** Rust keeps the draft's kind equal to the setup's, so the draft picks
   * the wizard and each wizard gets exactly its own draft. */
  const setupView = $derived(SetupDraftViews.of(vault.providerDraft))
  const showVaultPicker = $derived(
    vault.showLoginVaultPicker && !vault.keyringRecoveryOpen,
  )
  const sentinelPresentation = $derived(
    new SentinelLoginPresentationReader(vault),
  )
  $effect(() => sentinelPresentation.start())
  const showSentinelCeremony = $derived(
    sentinelPresentation.presentation.kind ===
      SentinelLoginPresentationKind.Ready &&
      sentinelPresentation.presentation.projection.ceremonyVisibility ===
        SentinelCeremonyVisibility.Visible,
  )
  const hasKnownLocalVault = $derived(
    vault.localVaultPresent || vault.localVaults.length > 0,
  )
  const showQrOnboarding = $derived(
    Boolean(
      enrollmentFromUrlPending && prefillEnrollmentCode && onUseEnrollmentCode,
    ),
  )
  const setupCatalog = new GuidedSetupCatalog(untrack(() => vault))
  const setupDirectory = new IdentityDirectoryLoader(untrack(() => vault))
  function setupCloud({ storeId, location }: CloudSetupTarget): void {
    const destination: UnlockDestination = {
      storeId,
      page: {
        kind: UnlockPageKind.KeyringCloud,
        location,
      },
    }
    void unlockTo(destination)
  }
  const standaloneSetup = $derived(
    appKind !== VaultApplication.Sentinel &&
      (setupRoute || vault.workspaceSection === WorkspaceSection.Setup) &&
      !showQrOnboarding && !storageOpen &&
      !newVaultOpen && !sentinelInvitationRequest && !sentinelParticipantResponsePending &&
      !sentinelOnboardingPackage && vault.identityPage === WorkspaceSection.Identities &&
      extensionConnectRequest.kind === ExtensionConnectIntentKind.Absent,
  )
  const choosingStorage = $derived(standaloneSetup && vault.deviceProtectionReady && setupCatalog.provisional)
  const confirmedFirstVault = $derived(standaloneSetup && !choosingStorage && setupCatalog.firstVaultConfirmed)
  const guidedStore = $derived(standaloneSetup ? setupCatalog.onlyStore : '')
  const lockedMethod = $derived(pinProtected || vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey)
  const discovering = $derived(standaloneSetup && lockedMethod &&
    vault.identityDirectory.kind !== IdentityDirectoryLoadKind.Ready)
  $effect(() => {
    if (discovering && vault.hasManager && vault.identityDirectory.kind === IdentityDirectoryLoadKind.Loading)
      untrack(() => void setupDirectory.reload())
  })
  let continuingUnlock = $state(false)
  const guidedUnlock = $derived(standaloneSetup && (setupCatalog.readingProtection || discovering || continuingUnlock ||
    (Boolean(guidedStore) && (lockedMethod || vault.deviceProtectionReady)) ||
    ((setupCatalog.provisional || Boolean(setupCatalog.unfinishedIdentity)) && lockedMethod)))
  async function unlockStandalone(): Promise<void> {
    continuingUnlock = true
    try {
      if (!guidedStore) return await resumeLocalSetup()
      const destination: UnlockDestination = {
        storeId: guidedStore,
        page: { kind: UnlockPageKind.Route, route: WorkspaceRoute.Setup },
      }
      await unlockTo(destination)
    } finally {
      continuingUnlock = false
    }
  }
  async function unlockGuidedPin(pin: string): Promise<void> {
    continuingUnlock = true
    try { await unlockWithPin(pin) } finally { continuingUnlock = false }
  }
  const deliveringShares = $derived(vault.sentinelGenesisPhase === SentinelGenesisPhase.DeliveringShares)
  const showLocalUnlock = $derived(
    hasKnownLocalVault && !deliveringShares && !storageOpen && !showVaultPicker,
  )
  const activeLoginVault = $derived.by((): LoginVaultEntry => {
    const selectedStoreId =
      vault.selectedLoginVault.kind === LoginVaultSelectionKind.Selected
        ? vault.selectedLoginVault.storeId
        : vault.activeVault.kind === ActiveVaultKind.Open
          ? vault.activeVault.storeId
          : ''
    for (const entry of vault.localVaults) {
      if (entry.storeId === selectedStoreId) {
        return { kind: LoginVaultEntryKind.Available, entry }
      }
    }
    for (const entry of vault.localVaults) {
      return { kind: LoginVaultEntryKind.Available, entry }
    }
    return { kind: LoginVaultEntryKind.Unavailable }
  })
  const selectedCardStoreId = $derived(
    showLocalUnlock && activeLoginVault.kind === LoginVaultEntryKind.Available
      ? activeLoginVault.entry.storeId
      : '',
  )
  // An identity this browser holds without any vault is shown as its card,
  // with New vault, never as the first screen that creates an identity.
  // Sentinel creates its vault from this chooser, beside the lone card that
  // making the initiator's key brings.
  const showCreateVault = $derived(
    (deliveringShares ||
      (!hasKnownLocalVault && (!identityCardsShown || appKind === VaultApplication.Sentinel))) &&
      !showQrOnboarding && !storageOpen && !showVaultPicker,
  )
  const invited = $derived(Boolean(sentinelInvitationRequest.trim()))
  const showVaultSetup = $derived(!showQrOnboarding && (showCreateVault || invited))
  /** With identity cards on screen, storage setup and restore open beside
   * the current card instead of as a sheet of their own. */
  const accessBesideCard = $derived(identityCardsShown && storageOpen)
  const setupPurpose = $derived.by(() => {
    switch (vault.keyringRecoveryOpen && vault.keyringRecoveryActive &&
      !addProviderOpen && !vault.identityInUse &&
      setupView.kind === SetupDraftForm.OAuth && setupView.draft.preset === 'google-drive') {
      case true: return LoginSetupPurpose.DriveRecovery
      case false: return LoginSetupPurpose.Connect
    }
  })
  const access = $derived.by((): LoginAccess => {
    switch (loginSetup.kind) {
      case LoginSetupKind.Active: {
        const request: ProviderSetupNameRequest = {
          vault,
          setup: loginSetup,
          localWords: I18N_KEYS.OnboardingLocalStorage,
        }
        return {
          kind: LoginAccessKind.Setup,
          provider: loginSetup.providerKind.type,
          name: new ProviderSetupName(request).text(),
          purpose: setupPurpose,
        }
      }
      case LoginSetupKind.Inactive:
        break
    }
    switch (addProviderOpen) {
      case true:
        return { kind: LoginAccessKind.AddProvider }
      case false:
        break
    }
    switch (vault.keyringRecoveryOpen) {
      case true:
        return { kind: LoginAccessKind.Recovery }
      case false:
        break
    }
    switch (showSentinelCeremony && !showLocalUnlock && !showVaultPicker) {
      case true:
        return { kind: LoginAccessKind.Ceremony }
      case false:
        return { kind: LoginAccessKind.Closed }
    }
  })
  async function createFromEmptyDrive(token: string): Promise<void> {
    if (!new FirstRunActions(vault).beginEmptyDriveCreation(token)) return
    await onCreateDeviceVault(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
  }

  function scanRecoveryProvider(): void | Promise<void> {
    return guidedBackup ? new ProviderConnectionActions(vault).listKeyringsForRecovery(I18N_KEYS.ExistingBackupEmpty) : onUnlock()
  }

  function handleFirstConnectSubmit(e: Event) {
    e.preventDefault()
    void scanRecoveryProvider()
  }

  $effect(() => {
    if (
      vault.sentinelGenesisPhase === SentinelGenesisPhase.DeliveringShares &&
      vault.syncProviders.length > 0 &&
      !showSetup &&
      !addProviderOpen
    ) {
      vault.keyringRecoveryOpen = false
    }
    if (showLocalUnlock && !vault.isInitializing) {
      untrack(() => void vault.prepareLocalLogin())
    }
    if (
      vault.deviceProtectionReady &&
      !deviceAuthorizationPending &&
      !vault.isAuthenticated &&
      (vault.syncProviders.length > 0 || vault.localVaultPresent)
    ) {
      untrack(() => void vault.refreshSentinelUnlockStatus())
    }
  })
</script>

{#snippet vaultSetupPanel(utilities?: Snippet)}
  <LoginCreateVaultChooser
    {...utilities ? { utilities } : {}}
    bind:returning
    {vault}
    {appKind}
    {isVerifying}
    {isInitializing}
    {onCreateDeviceVault}
    {onStartSentinelGenesis}
    {...sentinelGenesisHandlers}
    sentinelGenesisPhase={vault.sentinelGenesisPhase}
    sentinelGenesisRequest={vault.sentinelGenesisRequest}
    sentinelGenesisParticipants={vault.sentinelGenesisParticipants}
    sentinelGenesisDeliveries={vault.sentinelGenesisDeliveries}
    {sentinelInvitationRequest}
    {sentinelParticipantResponsePending}
    {sentinelParticipantResponse}
    {sentinelOnboardingPackage}
    {...onUseEnrollmentCode ? { onUseEnrollmentCode } : {}}
    {...onAcceptSentinelOnboardingPackage ? { onAcceptSentinelOnboardingPackage } : {}}
    {...onSentinelUnlocked ? { onFinishSentinelInvitation: onSentinelUnlocked } : {}}
    onConnectStorage={beginWelcomeRecovery}
  />
{/snippet}
{#snippet newVaultPanel(utilities?: Snippet)}
  {#if utilities}<div class="mx-auto mb-2 w-full max-w-[var(--setup-max-width)]">{@render utilities()}</div>{/if}
  <LoginNewVaultPanel
    {vault}
    {isVerifying}
    {isInitializing}
    onCreateVault={onCreateDeviceVault}
    onClose={() => (newVaultOpen = false)}
  />
{/snippet}
{#snippet sentinelCeremony()}
  <SentinelCeremonyPanel {vault} {isVerifying} {isInitializing} />
{/snippet}
{#snippet cardPinUnlock()}
  <CardPinUnlock
    {vault}
    {isVerifying}
    onUnlock={unlockWithPin}
    onCancel={() => {
      const fromIdentity = pinPrompt.kind === PinPromptKind.Identity
      pinPrompt = { kind: PinPromptKind.Closed }
      if (fromIdentity) void focusAfterRender('identity-unlock-action')
    }}
  />
{/snippet}
{#snippet vaultPicker()}
  <LoginVaultPicker
    {vault}
    vaults={vault.localVaults}
    {isVerifying}
    {isInitializing}
    onChooseVault={unlockVault}
  />
{/snippet}

{#snippet backupBack()}
  <GuidedBackupBack
    {vault} {showSetup} localFolder={setupView.kind === SetupDraftForm.LocalFolder}
    busy={isVerifying || isInitializing || backupConnecting || vault.googleOAuthBusy || vault.icloudOAuthBusy}
    onBack={showSetup ? leaveBackupProvider : leaveRecovery}
  />
{/snippet}
<!-- With identity cards, storage setup and restore sit beside the selected card. -->
{#snippet accessSheet(framed: boolean)}
  <section
    class="min-w-0 {framed ? 'nk-frame-sheet' : ''}"
    data-testid="login-access-sheet"
  >
    {#if !guidedBackup && access.kind !== LoginAccessKind.Closed}
      <LoginAccessHeading {vault} {framed} {access} onBack={leaveRecovery} />
    {:else if access.kind === LoginAccessKind.Setup}
      <h2 id="backup-service-heading" tabindex="-1" class="text-base font-semibold">{access.name}</h2>
    {/if}
    <div class="pt-4 {framed ? 'px-5 pb-5 sm:px-6 sm:pb-6' : ''}">
      {#if access.kind === LoginAccessKind.Ceremony}
        <SentinelCeremonyPanel
          {vault}
          {isVerifying}
          {isInitializing}
          {...onSentinelUnlocked ? { onUnlocked: onSentinelUnlocked } : {}}
        />
      {:else if access.kind === LoginAccessKind.Setup}
        {#if vault.remoteVaultChoices.identities.length > 0}
          {#key vault.remoteVaultChoices}
            <RemoteVaultChoice
              {vault}
              busy={isVerifying}
              {backupRestore}
              onApplied={scanRecoveryProvider}
            />
          {/key}
        {:else if setupView.kind === SetupDraftForm.OAuth}
          <OAuthProviderSetupWizard
            {vault}
            draft={setupView.draft}
            driveRecovery={access.purpose === LoginSetupPurpose.DriveRecovery}
            {backupRestore}
            {isVerifying}
            {isInitializing}
            {...guidedBackup ? {} : { onCancelSetup }}
            onConnect={scanRecoveryProvider}
            onCreateEmptyDrive={!guidedBackup && (appKind === VaultApplication.UnifiedDevelopment || appKind === VaultApplication.Simple)
              ? createFromEmptyDrive : false}
          />
        {:else if setupView.kind === SetupDraftForm.Github}
          <GitHubProviderSetupWizard
            {vault}
            draft={setupView.draft}
            {isVerifying}
            {isInitializing}
            {...guidedBackup ? {} : { onCancelSetup }}
            onConnect={scanRecoveryProvider}
          />
        {:else if setupView.kind === SetupDraftForm.S3}
          <S3ProviderSetupWizard
            bind:connecting={backupConnecting}
            {vault}
            idPrefix="login"
            {isVerifying}
            {isInitializing}
            {...guidedBackup ? {} : { onCancelSetup }}
            onConnect={scanRecoveryProvider}
          />
        {:else if setupView.kind === SetupDraftForm.LocalFolder}
          <LocalFolderProviderSetupWizard
            bind:folderBusy={backupConnecting}
            {vault}
            folder={setupView.draft}
            idPrefix="login"
            {isVerifying}
            {isInitializing}
            {...guidedBackup ? {} : { onCancelSetup }}
            onConnect={scanRecoveryProvider}
          />
        {:else}
          <form
            novalidate
            onsubmit={handleFirstConnectSubmit}
            class="space-y-4"
          >
            <ProviderSetupFields {vault} {onCancelSetup} />
            <div class="flex flex-col gap-2 sm:flex-row sm:justify-end">
              <Button
                type="submit"
                class="sm:min-w-[180px]"
                data-testid="connect-provider-btn"
              >
                {#if isInitializing}
                  <RefreshCw class="size-4 animate-spin" />
                  {vault.t(I18N_KEYS.OnboardingLoadingEngine)}
                {:else if isVerifying}
                  <RefreshCw class="size-4 animate-spin" />
                  {vault.t(I18N_KEYS.CommonConnecting)}
                {:else}
                  <ShieldCheck class="size-4" />
                  {vault.t(I18N_KEYS.CommonConnect)}
                {/if}
              </Button>
            </div>
          </form>
        {/if}
      {:else if access.kind === LoginAccessKind.AddProvider || access.kind === LoginAccessKind.Recovery}
        <LoginProviderManagement
          {vault}
          addingProvider={access.kind === LoginAccessKind.AddProvider}
          {...onCancelAddProvider ? { onCancelAddProvider } : {}}
          {guidedBackup}
          onBeginSetup={pickRecoveryProvider}
        />
      {/if}
    </div>
  </section>
{/snippet}

<!-- The extension joins the keyring, not a vault: once the keyring is
     unlocked it is approved right here, with no vault opened. -->
{#snippet extensionRequest(card: IdentityCardView)}
  {#if extensionConnectRequest.kind === ExtensionConnectIntentKind.Requested}
    {#if !vault.deviceProtectionReady}
      <ExtensionRequestPanel
        {vault}
        request={extensionConnectRequest.request}
        {card}
        busy={isVerifying || isInitializing}
        onUnlock={() => void unlockIdentity()}
      />
    {:else if vault.firstRun === FirstRunStage.Off}
      <!-- A keyring still being set up finishes first: its steps own the
           page, and the approval follows once it exists. -->
      <ExtensionConnectConsent
        {vault}
        request={extensionConnectRequest.request}
        onClose={onFinishExtensionConnect}
      />
    {/if}
  {/if}
{/snippet}

{#snippet accessSheetBeside()}
  {@render accessSheet(false)}
{/snippet}

<div
  class="w-full animate-in fade-in duration-300"
  data-testid="login-gate"
  data-local-vault={vault.localVaultPresent ? 'true' : 'false'}
>
  {#snippet hub()}
    <IdentitiesHub
      {vault}
      selectedStoreId={selectedCardStoreId}
      showCards={!showQrOnboarding}
      busy={isVerifying || isInitializing || vault.identityControl.busy}
      canAddVault={!showCreateVault && !showQrOnboarding}
      onOpenVault={unlockVault}
      onNewVault={openNewVault}
      onSelectVault={(storeId: string) => void selectVault(storeId)}
      onUnlockVault={unlockVaultInPlace}
      onManageVault={manageSection}
      onManageSection={manageSection}
      {...appKind !== VaultApplication.Sentinel ? { onSetupCloud: setupCloud } : {}}
      {...identityHealth ? { currentHealth: identityHealth } : {}}
      onUnlock={() => unlockIdentity()}
      onLock={lockIdentity}
      onNewIdentity={newIdentity}
      onRecoverIdentity={recoverKeyring}
      onUseIdentity={(target: IdentityVaultTarget) =>
        void identitySwitch.use(target.identityId)}
      onCardsShown={(shown: boolean) => (identityCardsShown = shown)}
      onClosePanels={closeSidePanels}
      {...accessBesideCard ? { accessPanel: accessSheetBeside } : {}}
      {...extensionConnectRequest.kind ===
        ExtensionConnectIntentKind.Requested && !newVaultOpen
        ? { requestPanel: extensionRequest }
        : {}}
      {...showLocalUnlock && !newVaultOpen && showSentinelCeremony
        ? { unlockPanel: sentinelCeremony }
        : {}}
      {...pinPrompt.kind !== PinPromptKind.Closed &&
      pinPrompt.kind !== PinPromptKind.FirstVault &&
      !vault.deviceProtectionReady
        ? { identityPrompt: cardPinUnlock }
        : {}}
      {...showVaultPicker && !newVaultOpen ? { vaultPicker } : {}}
      {...showVaultSetup
        ? { vaultSetup: vaultSetupPanel }
        : newVaultOpen &&
            (showLocalUnlock || showVaultPicker || identityCardsShown)
          ? { vaultSetup: newVaultPanel }
          : {}}
      vaultSetupOpen={newVaultOpen || invited || deliveringShares}
    >
      <div class="grid min-w-0 grid-cols-1 gap-3 [&:not(:has(*))]:hidden">
        {#if vault.sessionExpiredByIdle}
          <p
            class="nk-banner nk-banner-warning px-4 py-3 text-sm text-foreground"
            data-testid="login-session-expired"
            role="status"
          >
            {vault.t(I18N_KEYS.SessionExpiredIdle)}
          </p>
        {/if}

        {#if showQrOnboarding && onUseEnrollmentCode}
          <JoinThisDevice
            {vault}
            {isVerifying}
            code={prefillEnrollmentCode}
            {onUseEnrollmentCode}
          />
        {:else if !showVaultSetup && !accessBesideCard && access.kind !== LoginAccessKind.Closed}
          {@render accessSheet(true)}
        {/if}
      </div>
    </IdentitiesHub>
  {/snippet}

  {#if guidedBackup && vault.keyringRecoveryOpen}
    <ReceiverSetupGuide {vault} stage={ReceiverStage.Connect} navigation={backupBack}>
      {@render accessSheet(false)}
    </ReceiverSetupGuide>
  {:else if returning && !vault.keyringRecoveryOpen && !showSetup}
    {@render vaultSetupPanel()}
  {:else if choosingStorage}
    <FirstRunStorageStep {vault} />
  {:else if confirmedFirstVault}
    <LocalSetupStage {vault} step={LocalSetupStep.Vault} focusOnReturn="setup-resume-vault">
      <DeviceSetupVaultCopy {vault} />
      <Button disabled={isVerifying || isInitializing} id="setup-resume-vault" data-testid="setup-resume-vault" onclick={resumeLocalSetup}>
        {vault.t(I18N_KEYS.FirstRunVaultCreate)}
      </Button>
    </LocalSetupStage>
  {:else if guidedUnlock}
    <GuidedDeviceUnlock
      {vault}
      {isVerifying}
      {isInitializing}
      {pinProtected}
      discovering={setupCatalog.readingProtection ? !setupCatalog.protectionReadFailed : discovering && vault.identityDirectory.kind === IdentityDirectoryLoadKind.Loading}
      {...setupCatalog.protectionReadFailed ? { onRetry: () => vault.init() }
        : discovering && vault.identityDirectory.kind === IdentityDirectoryLoadKind.Failed
          ? { onRetry: () => setupDirectory.reload() } : {}}
      onUnlock={unlockStandalone}
      pinOpen={pinPrompt.kind === PinPromptKind.FirstVault || pinPrompt.kind === PinPromptKind.Vault}
      onUnlockPin={unlockGuidedPin}
      onCancelPin={() => (pinPrompt = { kind: PinPromptKind.Closed })}
      {...onLockScreen ? { onVisibility: onLockScreen } : {}}
    />
  {:else}
    {@render hub()}
  {/if}
</div>
