<script lang="ts">
  import { WorkspacePath, WorkspaceRoute, WorkspaceRouteLookupKind } from '$lib/app/workspace-route'
  import type { KeyringSectionTarget, KeyringVaultTarget } from '$lib/components/keyrings/keyring-card-model'
  import type { SentinelActionResult } from '$lib/vault/sentinel-genesis'
  import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { SetupDraftForm, SetupDraftViews } from '$lib/components/setup-draft-view'
  import LoginProviderSetup from '$lib/components/login/LoginProviderSetup.svelte'
  import GuidedBackupBack from '$lib/components/login/GuidedBackupBack.svelte'
  import { onDestroy, onMount, tick, untrack, type Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupDockBack from './login/SetupDockBack.svelte'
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
  import { DevicePassphrasePromptKind, type DevicePassphrasePrompt } from './device-passphrase-state'
  import PasskeyAuthOverlay from './PasskeyAuthOverlay.svelte'
  import GuidedDeviceUnlock from '$lib/components/login/GuidedDeviceUnlock.svelte'
  import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
  import { KeyringDirectoryLoadKind } from '$lib/components/devices-access/keyring-directory-view'
  import KeyringUtilities from './KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from './keyring-utilities-layout'
  import { WelcomeHeader } from './app/welcome-header.svelte'
  import { RecoveryReturn } from './login/recovery-return.svelte'
  import MobileReturningVault from './login/MobileReturningVault.svelte'
  import { ReturningVault, ReturningVaultDestination } from './login/returning-vault'
  import KeyringsHub from '$lib/components/keyrings/KeyringsHub.svelte'
  import ExtensionRequestPanel from '$lib/components/keyrings/ExtensionRequestPanel.svelte'
  import ExtensionConnectConsent from '$lib/components/ExtensionConnectConsent.svelte'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
  import type { KeyringCardView } from '$lib/components/keyrings/keyring-card-model'
  import { ExtensionConnectIntentKind, type ExtensionConnectIntent } from '$lib/app/route-state'
  import {
    DeviceProtectionStatus,
    type NookKeyringHealth,
    type StartSentinelGenesisArgs,
  } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type { ProviderKind } from '$lib/auth/providers'
  import { VaultWorkspaceActions, WorkspaceSectionRoute } from '$lib/vault/ui'
  import { ProviderConnectionActions } from '$lib/vault/provider-connection'
  import { FirstRunActions, ProviderFolderBinding, type BackupRestore, type RecoveredBackup } from '$lib/vault/first-run'
  import { KeyringPages } from '$lib/vault/keyring-pages'
  import { GuidedSetupCatalog, LoginVaultEntryKind, type LoginVaultEntry } from '$lib/components/login/login-unlock-state'
  import { focusAfterRender } from '$lib/components/login/focus-after-render'
  import LoginCreateVaultChooser from '$lib/components/login/LoginCreateVaultChooser.svelte'
  import { SentinelGenesisChooserBinding } from '$lib/components/login/sentinel-genesis-chooser-handlers'
  import LoginVaultPicker from '$lib/components/login/LoginVaultPicker.svelte'
  import LoginNewVaultPanel from '$lib/components/login/LoginNewVaultPanel.svelte'
  import LoginProviderManagement from '$lib/components/login/LoginProviderManagement.svelte'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import { FirstRunStage, NewKeyringStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import type { CloudSetupTarget } from '$lib/components/keyrings/protection-step'
  import { UnlockPageKind, unlockLocation, type UnlockDestination, type UnlockPage } from '$lib/components/keyrings/card-unlock'
  import { LockedKeyringSwitch } from '$lib/components/keyrings/keyring-switch'
  import { DeviceProtectionActions, DeviceProtectionActionOutcome } from '$lib/vault/device-protection.svelte'
  import { deviceKeySetupNeeded } from '$lib/vault/device-key-unlock'
  import SentinelCeremonyPanel from '$lib/components/login/SentinelCeremonyPanel.svelte'
  import { SentinelCeremonyVisibility } from '$lib/vault/sentinel-unlock'
  import { SentinelLoginPresentationReader, SentinelLoginPresentationKind } from '$lib/vault/sentinel-login-presentation.svelte'
  import RemoteVaultChoice from '$lib/components/login/RemoteVaultChoice.svelte'
  import { ProviderSetupName, type ProviderSetupNameRequest } from '$lib/components/provider-setup-name'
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
    keyringHealth,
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
    /** Unlock the selected vault from its keyring card: this browser's key
     * unlocks on the card, never in the page-level sheet. */
    onUnlockOnCard: () => void | Promise<void>
    /** How the keyring is protected; its unlocked card offers the
     * checklist before any vault is open. */
    keyringHealth?: NookKeyringHealth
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
     * beside the current keyring's card. */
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

  // Direct invitation Back mounts this gate with the chooser already open.
  // Keep that route independent of the hub while its directory is loading.
  const returningOnEntry = untrack(() => returning)
  const header = WelcomeHeader.current()
  let newVaultOpen = $state(false)
  let newVaultOrigin: { epoch: number; action: string } | false = false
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
    else if (header && mobileRecovery && hasKnownLocalVault)
      recoveryReturn.restore(header)
  }

  function pickRecoveryProvider(cloud: ProviderKind): void {
    if (guidedBackup) {
      const restore: BackupRestore = (backup) => {
        const selection: RecoveredBackup = {
          binding: cloud.type === 'oauth-file' ? ProviderFolderBinding.DriveFolder : ProviderFolderBinding.Named,
          cloud,
          keyringId: backup.keyringId,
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
  // keyring to continue here.
  onMount(() => {
    if (vault.keyringRecoveryOpen && !vault.keyringRecoveryActive)
      vault.beginKeyringRecovery()
    if (vault.keyringRecoveryOpen && mobileRecovery) void focusAfterRender('login-access-heading')
  })

  /** Opening a locked vault's row selects that vault without unlocking it. */
  async function selectVault(storeId: string): Promise<void> {
    if (selectedCardStoreId === storeId) return
    await openVaultFromCard(storeId)
  }

  /** "New vault" on the keyring card creates a vault here. */
  function openNewVault(action = ''): void {
    newVaultOrigin = action ? { epoch: vault.sessionEpoch, action } : false
    newVaultOpen = true
  }

  function closeNewVault(): void {
    if (header && mobileHome && newVaultOrigin && newVaultOrigin.epoch === vault.sessionEpoch)
      header.returningAction = newVaultOrigin.action
    newVaultOpen = false
  }

  /** Recover a keyring kept on a sync provider: the restore page lists the
   * provider's keyrings beside the cards. */
  function recoverKeyring(): void {
    newVaultOpen = false
    vault.beginKeyringRecovery()
    vault.keyringRecoveryOpen = true
    if (returning || mobileRecovery) void focusAfterRender('login-access-heading')
  }

  /** A page chosen from Manage on a locked card: unlock, then open it. A
   * keyring with no vault to open shows its pages without one. */
  const keyringPages = new KeyringPages(untrack(() => vault))
  function manageSection(target: KeyringSectionTarget): void {
    if (!target.storeId) return keyringPages.manage(target.section)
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

  /** This browser has no protected key to unlock yet: it is set up first. */
  const setupNeeded = $derived(
    deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )

  let devicePassphrasePrompt = $state.raw<DevicePassphrasePrompt>({ kind: DevicePassphrasePromptKind.Closed })

  function closeDevicePassphrase(): void {
    devicePassphrasePrompt = { kind: DevicePassphrasePromptKind.Closed }
  }

  async function finishDevicePassphrase(): Promise<void> {
    const prompt = devicePassphrasePrompt
    closeDevicePassphrase()
    switch (prompt.kind) {
      case DevicePassphrasePromptKind.Closed:
        return
      case DevicePassphrasePromptKind.Keyring:
      case DevicePassphrasePromptKind.Vault:
        switch (vault.sessionEpoch) {
          case prompt.epoch:
            await keyringSwitch.loadProvidersOnceUnlocked()
            break
          default:
            return
        }
    }
    switch (vault.sessionEpoch) {
      case prompt.epoch:
        break
      default:
        return
    }
    switch (vault.errorMsg) {
      case '':
        break
      default:
        return
    }
    switch (prompt.kind) {
      case DevicePassphrasePromptKind.Vault:
        return openSelectedVault(prompt.destination)
      case DevicePassphrasePromptKind.Keyring:
        return resumeLocalSetup()
    }
  }

  /** Unlock on a locked card unlocks the keyring, and no vault is opened:
   * a vault opens from its row. */
  async function unlockKeyring(): Promise<void> {
    if (vault.deviceProtectionReady || isVerifying) return
    if (vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase) {
      devicePassphrasePrompt = { kind: DevicePassphrasePromptKind.Keyring, epoch: vault.sessionEpoch }
      return
    }
    const keyringOnly: Parameters<
      DeviceProtectionActions['unlockDeviceProtection']
    >[0] = { initializeSession: false }
    const epoch = vault.sessionEpoch
    const result = await new DeviceProtectionActions(vault).unlockDeviceProtection(keyringOnly)
    if (vault.sessionEpoch !== epoch || result !== DeviceProtectionActionOutcome.Ready) return
    await keyringSwitch.loadProvidersOnceUnlocked()
  }

  const mobile = new ReturningVault(untrack(() => vault))
  const recoveryReturn = new RecoveryReturn(mobile)
  let managingEpoch = $state<number | false>(false)
  const mobileRecovery = $derived(mobile.viewport.compact && managingEpoch !== vault.sessionEpoch && !returning)
  function backToVault(): void {
    managingEpoch = false
    if (header) header.returningAction = 'mobile-returning-manage-all'
  }
  const unlockVault = (storeId: string) => void unlockTo(vaultDestination(storeId))
  const keyringSwitch = new LockedKeyringSwitch(untrack(() => vault))

  /** Lock on a card whose keyring is unlocked without an open vault. */
  const lockKeyring = (): void => vault.lockKeyringKey()

  /** A vault row on a locked card unlocks that vault. Locking keeps the
   * page the URL names, so a management page resumes; otherwise the vault
   * opens. */
  function vaultDestination(storeId: string): UnlockDestination {
    const current = new WorkspacePath(window.location.pathname).route
    const page: UnlockPage =
      current.kind === WorkspaceRouteLookupKind.Unknown
        ? { kind: UnlockPageKind.Stay }
        : {
            kind: UnlockPageKind.Route,
            route: vault.unlockReturn.routeFrom(current.route),
          }
    return { storeId, page }
  }

  /** Unlock from a vault's panel: stay on the keyrings page, where the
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
                : WorkspaceRoute.Keyrings,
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
        !(await keyringPages.selectCardVault(destination.storeId))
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
      if (destination instanceof ReturningVaultDestination || destination.storeId !== selectedCardStoreId) {
        if (vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase) {
          devicePassphrasePrompt = { kind: DevicePassphrasePromptKind.Vault, epoch: vault.sessionEpoch, destination }
          return
        }
        const epoch = vault.sessionEpoch
        await unlockKeyring()
        if (vault.sessionEpoch !== epoch || !vault.deviceProtectionReady || vault.errorMsg) return
      }
    }
    await openSelectedVault(destination)
  }

  /** With the keyring unlocked, select the destination's vault and open it. */
  async function openSelectedVault(
    destination: UnlockDestination,
  ): Promise<void> {
    if (destination instanceof ReturningVaultDestination) {
      const epoch = vault.sessionEpoch
      if (!(await keyringPages.selectCardVault(destination.storeId))) return
      await tick()
      if (vault.sessionEpoch !== epoch || !vault.deviceProtectionReady) return
    } else if (destination.storeId !== selectedCardStoreId) {
      await openVaultFromCard(destination.storeId)
      await tick()
    }
    if (vault.errorMsg || isVerifying) return
    await onUnlockOnCard()
  }

  async function resumeLocalSetup(): Promise<void> {
    if (isVerifying) return
    if (!vault.deviceProtectionReady) {
      await unlockKeyring()
    }
    if (!confirmedFirstVault || !vault.deviceProtectionReady) return
    await new FirstRunActions(vault).createFirstVault()
  }

  function newKeyring(): void {
    vault.newKeyring = NewKeyringStage.Name
  }

  /** Keyring cards carry the vaults; the storage sheet then opens only
   * when asked for (New vault, Add provider). */
  let keyringCardsShown = $state(false)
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
  const setupDirectory = new KeyringDirectoryLoader(untrack(() => vault))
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
  const setupContext = $derived(
    appKind !== VaultApplication.Sentinel &&
      !showQrOnboarding && !storageOpen &&
      !sentinelInvitationRequest && !sentinelParticipantResponsePending &&
      !sentinelOnboardingPackage && vault.keyringPage === WorkspaceSection.Keyrings &&
      extensionConnectRequest.kind === ExtensionConnectIntentKind.Absent,
  )
  const setupAvailable = $derived(setupContext && !newVaultOpen)
  const mobileHome = $derived(setupContext && mobile.home && !showSentinelCeremony)
  const standaloneSetup = $derived(
    setupAvailable && (setupRoute || vault.workspaceSection === WorkspaceSection.Setup),
  )
  const protectedWelcome = $derived(
    setupAvailable && vault.firstRun === FirstRunStage.Welcome && setupCatalog.canReturnToWelcome,
  )
  const choosingStorage = $derived(standaloneSetup && vault.deviceProtectionReady && setupCatalog.provisional)
  // On reload the provisional key is restored, but the setup step is not.
  // Enter Storage only for the active choice, just before local creation.
  function resumeStorage(): void {
    if (choosingStorage && vault.firstRun === FirstRunStage.Off)
      vault.firstRun = FirstRunStage.Storage
  }
  const confirmedFirstVault = $derived(standaloneSetup && !choosingStorage && setupCatalog.firstVaultConfirmed)
  const guidedStore = $derived(standaloneSetup ? setupCatalog.onlyStore : '')
  const lockedMethod = $derived(vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey ||
    vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase)
  const discovering = $derived(standaloneSetup && lockedMethod &&
    vault.keyringDirectory.kind !== KeyringDirectoryLoadKind.Ready)
  $effect(() => {
    if (discovering && vault.hasManager && vault.keyringDirectory.kind === KeyringDirectoryLoadKind.Loading)
      untrack(() => void setupDirectory.reload())
  })
  let continuingUnlock = $state(false)
  const guidedUnlock = $derived(standaloneSetup && (setupCatalog.readingProtection || discovering || continuingUnlock ||
    (Boolean(guidedStore) && (lockedMethod || vault.deviceProtectionReady)) ||
    ((setupCatalog.provisional || Boolean(setupCatalog.unfinishedKeyring)) && lockedMethod)))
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
  // A keyring this browser holds without any vault is shown as its card,
  // with New vault, never as the first screen that creates a keyring.
  // Sentinel creates its vault from this chooser, beside the lone card that
  // making the initiator's key brings.
  const showCreateVault = $derived(
    (deliveringShares ||
      (!hasKnownLocalVault && (!keyringCardsShown || appKind === VaultApplication.Sentinel))) &&
      !showQrOnboarding && !storageOpen && !showVaultPicker,
  )
  const invited = $derived(Boolean(sentinelInvitationRequest.trim()))
  const showVaultSetup = $derived(!showQrOnboarding && (showCreateVault || invited))
  /** With keyring cards on screen, storage setup and restore open beside
   * the current card instead of as a sheet of their own. */
  const accessBesideCard = $derived(keyringCardsShown && storageOpen)
  const setupPurpose = $derived.by(() => {
    switch (vault.keyringRecoveryOpen && vault.keyringRecoveryActive &&
      !addProviderOpen && !vault.keyringInUse &&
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

{#if devicePassphrasePrompt.kind !== DevicePassphrasePromptKind.Closed && devicePassphrasePrompt.epoch === vault.sessionEpoch && vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase}
  <PasskeyAuthOverlay
    {vault}
    initializeSession={false}
    onDismiss={closeDevicePassphrase}
    onProtectionReady={() => void finishDevicePassphrase()}
  />
{/if}

{#snippet vaultSetupPanel(utilities?: Snippet)}
  <LoginCreateVaultChooser
    {...utilities ? { utilities } : {}}
    bind:returning
    {...onLockScreen ? { onLockScreen } : {}}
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
    returningPage={mobileHome && managingEpoch !== vault.sessionEpoch}
    onClose={closeNewVault}
  />
{/snippet}
{#snippet sentinelCeremony()}
  <SentinelCeremonyPanel {vault} {isVerifying} {isInitializing} />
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
<!-- With keyring cards, storage setup and restore sit beside the selected card. -->
{#snippet accessSheet(framed: boolean)}
  <section
    class="min-w-0 {framed ? 'nk-frame-sheet' : ''}"
    class:login-provider-access={access.kind === LoginAccessKind.Setup}
    data-testid="login-access-sheet"
  >
    {#if !guidedBackup && access.kind !== LoginAccessKind.Closed && access.kind !== LoginAccessKind.AddProvider}
      <div class="grid min-w-0 gap-4 {framed ? 'px-5 pt-5 sm:px-6' : ''}">
        {#if access.kind === LoginAccessKind.Setup && !vault.remoteVaultChoices.keyrings.length}
          <SetupDockBack
            label={vault.t(I18N_KEYS.CommonBack)}
            testId={setupView.kind === SetupDraftForm.LocalFolder
              ? 'login-local-folder-change-provider'
              : 'cancel-provider-setup'}
            disabled={setupView.kind === SetupDraftForm.S3 && (isInitializing || isVerifying || backupConnecting)}
            onBack={onCancelSetup}
          />
        {/if}
        <LoginAccessHeading {vault} {access} onBack={leaveRecovery} />
      </div>
    {:else if access.kind === LoginAccessKind.Setup}
      <h2 id="backup-service-heading" tabindex="-1" class="setup-title">{access.name}</h2>
    {/if}
    <div
      class:pt-4={!guidedBackup || access.kind !== LoginAccessKind.Recovery}
      class={framed ? 'px-5 pb-5 sm:px-6 sm:pb-6' : ''}
    >
      {#if access.kind === LoginAccessKind.Ceremony}
        <SentinelCeremonyPanel
          {vault}
          {isVerifying}
          {isInitializing}
          {...onSentinelUnlocked ? { onUnlocked: onSentinelUnlocked } : {}}
        />
      {:else if access.kind === LoginAccessKind.Setup}
        {#if vault.remoteVaultChoices.keyrings.length > 0}
          {#key vault.remoteVaultChoices}
            <RemoteVaultChoice
              {vault}
              busy={isVerifying}
              {backupRestore}
              onApplied={scanRecoveryProvider}
            />
          {/key}
        {:else}
          <LoginProviderSetup
            {vault}
            {setupView}
            {isVerifying}
            {isInitializing}
            {backupRestore}
            bind:backupConnecting
            driveRecovery={access.purpose === LoginSetupPurpose.DriveRecovery}
            onConnect={scanRecoveryProvider}
            onCreateEmptyDrive={!guidedBackup && (appKind === VaultApplication.UnifiedDevelopment || appKind === VaultApplication.Simple)
              ? createFromEmptyDrive : false}
          />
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
{#snippet extensionRequest(card: KeyringCardView)}
  {#if extensionConnectRequest.kind === ExtensionConnectIntentKind.Requested}
    {#if !vault.deviceProtectionReady}
      <ExtensionRequestPanel
        {vault}
        request={extensionConnectRequest.request}
        {card}
        busy={isVerifying || isInitializing}
        onUnlock={() => void unlockKeyring()}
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
    <KeyringsHub
      {vault}
      selectedStoreId={selectedCardStoreId}
      showCards={!showQrOnboarding}
      busy={isVerifying || isInitializing || vault.keyringControl.busy}
      canAddVault={!showCreateVault && !showQrOnboarding}
      onOpenVault={unlockVault}
      onNewVault={() => openNewVault()}
      onSelectVault={(storeId: string) => void selectVault(storeId)}
      onUnlockVault={unlockVaultInPlace}
      onManageVault={manageSection}
      onManageSection={manageSection}
      {...appKind !== VaultApplication.Sentinel ? { onSetupCloud: setupCloud } : {}}
      {...keyringHealth ? { currentHealth: keyringHealth } : {}}
      onUnlock={() => unlockKeyring()}
      onLock={lockKeyring}
      onNewKeyring={newKeyring}
      onRecoverKeyring={recoverKeyring}
      onUseKeyring={(target: KeyringVaultTarget) =>
        void keyringSwitch.use(target.keyringId)}
      onCardsShown={(shown: boolean) => (keyringCardsShown = shown)}
      onClosePanels={closeSidePanels}
      {...accessBesideCard ? { accessPanel: accessSheetBeside } : {}}
      {...extensionConnectRequest.kind ===
        ExtensionConnectIntentKind.Requested && !newVaultOpen
        ? { requestPanel: extensionRequest }
        : {}}
      {...showLocalUnlock && !newVaultOpen && showSentinelCeremony
        ? { unlockPanel: sentinelCeremony }
        : {}}
      {...showVaultPicker && !newVaultOpen ? { vaultPicker } : {}}
      {...showVaultSetup
        ? { vaultSetup: vaultSetupPanel }
        : newVaultOpen &&
            (showLocalUnlock || showVaultPicker || keyringCardsShown)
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
    </KeyringsHub>
  {/snippet}

  {#if guidedBackup && vault.keyringRecoveryOpen}
    <ReceiverSetupGuide {vault} stage={ReceiverStage.Connect} navigation={backupBack}>
      {@render accessSheet(false)}
    </ReceiverSetupGuide>
  {:else if mobileRecovery && vault.keyringRecoveryOpen}
    {@render accessSheet(false)}
  {:else if protectedWelcome}
    {#snippet utilities()}
      <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />
    {/snippet}
    {@render vaultSetupPanel(utilities)}
  <!-- Keep the welcome hub mounted while showing existing vault routes.
       A returning invitation can also originate outside the setup chooser. -->
  {:else if returning && !vault.keyringRecoveryOpen && !showSetup &&
    (returningOnEntry || !showVaultSetup || choosingStorage || confirmedFirstVault || guidedUnlock)}
    {@render vaultSetupPanel()}
  {:else if choosingStorage}
    <FirstRunStorageStep {vault} {resumeStorage} />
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
      discovering={setupCatalog.readingProtection ? !setupCatalog.protectionReadFailed : discovering && vault.keyringDirectory.kind === KeyringDirectoryLoadKind.Loading}
      {...setupCatalog.protectionReadFailed ? { onRetry: () => vault.init() }
        : discovering && vault.keyringDirectory.kind === KeyringDirectoryLoadKind.Failed
          ? { onRetry: () => setupDirectory.reload() } : {}}
      onUnlock={unlockStandalone}
      {...onLockScreen ? { onVisibility: onLockScreen } : {}}
    />
  {:else if mobileHome && !newVaultOpen && managingEpoch === vault.sessionEpoch}
    <SetupDockBack label={vault.t(I18N_KEYS.CommonBack)} testId="mobile-returning-back" disabled={isVerifying || isInitializing} onBack={backToVault} />
    {@render hub()}
  {:else if mobileHome && newVaultOpen}
    {@render newVaultPanel()}
  {:else if mobileHome && (lockedMethod || vault.deviceProtectionReady) && hasKnownLocalVault}
    <MobileReturningVault
      {vault}
      selectedStoreId={mobile.selectedStoreId}
      busy={isVerifying || isInitializing || vault.keyringControl.busy || vault.keyringTransitionPending}
      passphrase={vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase}
      onOpenVault={(storeId: string) => void unlockTo(new ReturningVaultDestination(vaultDestination(storeId)))}
      onNewVault={() => openNewVault('mobile-returning-open')}
      onUnlock={unlockKeyring}
      onLock={lockKeyring}
      onNewKeyring={newKeyring}
      onNewVaultFromMenu={() => openNewVault('mobile-returning-create-vault')}
      onJoinKeyring={recoverKeyring}
      onManageAll={() => (managingEpoch = vault.sessionEpoch)}
      onUseKeyring={(keyringId: string) => void keyringSwitch.use(keyringId)}
      {...onLockScreen ? { onVisibility: onLockScreen } : {}}
    />
  {:else}
    {@render hub()}
  {/if}
</div>
