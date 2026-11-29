<script lang="ts">
  import {
    WorkspaceLocation,
    WorkspacePath,
    WorkspaceRouteLookupKind,
  } from '$lib/app/workspace-route'
  import type {
    IdentitySectionTarget,
    IdentityVaultTarget,
  } from '$lib/components/identities/identity-card-model'
  import type { SentinelActionResult } from '$lib/vault/sentinel-genesis'
  import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { ChevronRight, RefreshCw, ShieldCheck } from '@lucide/svelte'
  import {
    SetupDraftForm,
    SetupDraftViews,
  } from '$lib/components/setup-draft-view'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import { onMount, tick, untrack, type ComponentProps } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceSetupGuide from '$lib/components/login/DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from '$lib/components/login/DeviceSetupVaultCopy.svelte'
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
    NookIdentityLocalAccessKind,
    type NookIdentityHealth,
    type StartSentinelGenesisArgs,
  } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import type { ProviderKind } from '$lib/auth/providers'
  import { WorkspaceRoute } from '$lib/app/workspace-route'
  import { WorkspaceSectionRoute } from '$lib/vault/ui'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { IdentityPages } from '$lib/vault/identity-pages'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import ProviderSetupFields from '$lib/components/ProviderSetupFields.svelte'
  import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
  import GitHubProviderSetupWizard from '$lib/components/GitHubProviderSetupWizard.svelte'
  import LocalFolderProviderSetupWizard from '$lib/components/LocalFolderProviderSetupWizard.svelte'
  import S3ProviderSetupWizard from '$lib/components/S3ProviderSetupWizard.svelte'
  import {
    LoginVaultEntryKind,
    type LoginVaultEntry,
  } from '$lib/components/login/login-unlock-state'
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
  import CardPinUnlock from '$lib/components/identities/CardPinUnlock.svelte'
  import {
    PinPromptKind,
    UnlockPageKind,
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

  type CreateVaultChooserOptionalProps = Partial<
    Pick<
      ComponentProps<typeof LoginCreateVaultChooser>,
      | 'onAcceptSentinelOnboardingPackage'
      | 'onFinishSentinelInvitation'
      | 'onUseEnrollmentCode'
    >
  >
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
  type LoginVaultPickerProps = ComponentProps<typeof LoginVaultPicker>
  type SentinelCeremonyOptionalProps = Partial<
    Pick<ComponentProps<typeof SentinelCeremonyPanel>, 'onUnlocked'>
  >
  type ProviderManagementOptionalProps = Partial<
    Pick<ComponentProps<typeof LoginProviderManagement>, 'onCancelAddProvider'>
  >
  const createVaultChooserOptionalProps = $derived.by(() => {
    const props: CreateVaultChooserOptionalProps = {}
    if (onUseEnrollmentCode) props.onUseEnrollmentCode = onUseEnrollmentCode
    if (onAcceptSentinelOnboardingPackage)
      props.onAcceptSentinelOnboardingPackage =
        onAcceptSentinelOnboardingPackage
    if (onSentinelUnlocked)
      props.onFinishSentinelInvitation = onSentinelUnlocked
    return props
  })
  const sentinelCeremonyOptionalProps = $derived.by(() => {
    const props: SentinelCeremonyOptionalProps = {}
    if (onSentinelUnlocked) props.onUnlocked = onSentinelUnlocked
    return props
  })
  const providerManagementOptionalProps = $derived.by(() => {
    const props: ProviderManagementOptionalProps = {}
    if (onCancelAddProvider) props.onCancelAddProvider = onCancelAddProvider
    return props
  })

  let newVaultOpen = $state(false)

  /** Close what is open beside the card (New vault, keyring recovery,
   * provider setup) when another panel opens there. */
  function closeSidePanels(): void {
    newVaultOpen = false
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
  }

  /** A page chosen from Manage on a locked card: unlock, then open it. An
   * identity with no vault to open shows its pages without one. */
  const identityPages = new IdentityPages(untrack(() => vault))
  function manageSection(target: IdentitySectionTarget): void {
    if (!target.storeId) return identityPages.manage(target.section)
    const destination: UnlockDestination = {
      storeId: target.storeId,
      page: {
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
        : { kind: UnlockPageKind.Route, route: WorkspaceRoute.Identities }
    const destination: UnlockDestination = { storeId, page }
    void unlockTo(destination)
  }

  /** Unlock a vault right away, as its Unlock button would, and open the
   * workspace on `route` once it is unlocked. */
  async function unlockTo(destination: UnlockDestination): Promise<void> {
    // A new attempt replaces the last failure shown on the card.
    vault.errorMsg = ''
    if (destination.page.kind === UnlockPageKind.Route) {
      const navigation = new WorkspaceLocation(
        destination.page.route,
      ).navigate()
      if (navigation.isErr()) {
        vault.errorMsg = vault.t(navigation.error.translationKey)
        return
      }
      const routeRequest: Parameters<
        VaultWorkspaceActions['applyWorkspaceRoute']
      >[0] = { route: destination.page.route }
      new VaultWorkspaceActions(vault).applyWorkspaceRoute(routeRequest)
    }
    // Opening a vault reads it with the device key. A PIN is asked for on
    // the card. Choosing another vault reads it, so the key is unlocked
    // first. The selected vault unlocks through the card unlock, with this
    // browser's passkey; a failure and its recovery stay on the card. A
    // browser without a key yet (after a reset) sets one up in the sheet.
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
  /** Rust keeps the draft's kind equal to the setup's, so the draft picks
   * the wizard and each wizard gets exactly its own draft. */
  const setupView = $derived(SetupDraftViews.of(vault.providerDraft))
  const driveRecovery = $derived(
    showSetup &&
      vault.keyringRecoveryOpen &&
      vault.keyringRecoveryActive &&
      !addProviderOpen &&
      !vault.identityInUse &&
      setupView.kind === SetupDraftForm.OAuth &&
      setupView.draft.preset === 'google-drive',
  )
  function setupIs(type: ProviderKind['type']): boolean {
    return (
      loginSetup.kind === LoginSetupKind.Active &&
      loginSetup.providerKind.type === type
    )
  }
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
  const singleLocalIdentity = $derived.by(() => {
    const directory = vault.identityDirectory
    if (
      appKind === VaultApplication.Sentinel ||
      hasKnownLocalVault ||
      showQrOnboarding ||
      showSetup ||
      addProviderOpen ||
      vault.keyringRecoveryOpen ||
      newVaultOpen ||
      vault.identityPage !== WorkspaceSection.Identities ||
      extensionConnectRequest.kind === ExtensionConnectIntentKind.Requested ||
      directory.kind !== IdentityDirectoryLoadKind.Ready
    )
      return ''
    const [identity] = directory.view.identities
    return directory.view.identities.length === 1 &&
      identity?.localAccess === NookIdentityLocalAccessKind.CurrentBrowser &&
      identity.vaults.length === 0
      ? identity.identityId
      : ''
  })
  // The directory records local vault access. A newly enrolled browser also
  // owns the remote vaults in its signed log, before it downloads any of them.
  const confirmedFirstVault = $derived.by(() => {
    const snapshot = vault.identityControl.snapshot
    return (
      vault.deviceProtectionReady &&
      Boolean(singleLocalIdentity) &&
      snapshot !== false &&
      snapshot.identityId === singleLocalIdentity &&
      snapshot.standing === 'member' &&
      snapshot.vaults.length === 0
    )
  })
  const awaitingUnlock = $derived(
    Boolean(singleLocalIdentity) &&
      (pinProtected ||
        vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey),
  )
  const showManagementDisclosure = $derived(
    confirmedFirstVault || awaitingUnlock,
  )
  let managementOpen = $state(false)
  const showLocalUnlock = $derived(
    hasKnownLocalVault &&
      vault.sentinelGenesisPhase !== SentinelGenesisPhase.DeliveringShares &&
      !showSetup &&
      !addProviderOpen &&
      !vault.keyringRecoveryOpen &&
      !showVaultPicker,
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
  const showQrOnboarding = $derived(
    Boolean(
      enrollmentFromUrlPending && prefillEnrollmentCode && onUseEnrollmentCode,
    ),
  )
  // An identity this browser holds without any vault is shown as its card,
  // with New vault, never as the first screen that creates an identity.
  // Sentinel creates its vault from this chooser, beside the lone card that
  // making the initiator's key brings.
  const showCreateVault = $derived(
    (vault.sentinelGenesisPhase === SentinelGenesisPhase.DeliveringShares ||
      (!vault.localVaultPresent &&
        vault.localVaults.length === 0 &&
        (!identityCardsShown || appKind === VaultApplication.Sentinel))) &&
      !showQrOnboarding &&
      !showSetup &&
      !addProviderOpen &&
      !vault.keyringRecoveryOpen &&
      !showVaultPicker,
  )
  // A browser without a keyring creates one or recovers one: provider
  // setup opens here only for keyring recovery or to add a provider.
  const showProviderSetup = $derived(
    (vault.keyringRecoveryOpen || addProviderOpen) &&
      !showSetup &&
      !showLocalUnlock &&
      !showCreateVault,
  )
  const showAccessSheet = $derived(
    (showSentinelCeremony && !showLocalUnlock && !showVaultPicker) ||
      showSetup ||
      showProviderSetup,
  )
  /** With identity cards on screen, storage setup and restore open beside
   * the current card instead of as a sheet of their own. */
  const accessBesideCard = $derived(
    identityCardsShown && showAccessSheet && (showSetup || showProviderSetup),
  )
  const isUnlocking = $derived(
    isVerifying && (showLocalUnlock || showSetup) && !showSetup,
  )
  const setupProviderName = $derived.by(() => {
    const request: ProviderSetupNameRequest = {
      vault,
      setup: loginSetup,
      localWords: I18N_KEYS.OnboardingLocalStorage,
    }
    return new ProviderSetupName(request).text()
  })
  async function createFromEmptyDrive(token: string): Promise<void> {
    if (!new FirstRunActions(vault).beginEmptyDriveCreation(token)) return
    await onCreateDeviceVault(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
  }

  function handleFirstConnectSubmit(e: Event) {
    e.preventDefault()
    void onUnlock()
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

{#snippet vaultSetupPanel()}
  <LoginCreateVaultChooser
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
    {...createVaultChooserOptionalProps}
    onConnectStorage={() => {
      vault.beginKeyringRecovery()
      vault.keyringRecoveryOpen = true
    }}
  />
{/snippet}
{#snippet newVaultPanel()}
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
    onCancel={() => (pinPrompt = { kind: PinPromptKind.Closed })}
  />
{/snippet}
{#snippet vaultPicker()}
  <LoginVaultPicker
    {vault}
    vaults={vault.localVaults}
    {isVerifying}
    {isInitializing}
    onChooseVault={(
      storeId: Parameters<LoginVaultPickerProps['onChooseVault']>[0],
    ) => unlockVault(storeId)}
  />
{/snippet}

<!-- Storage setup and restore. With identity cards it sits beside the
     current card (framed by it); otherwise it is its own sheet. -->
{#snippet accessSheet(framed: boolean)}
  <section
    class="min-w-0 {framed ? 'nk-frame-sheet' : ''}"
    data-testid="login-access-sheet"
  >
    <header
      class="flex items-center gap-3 border-b border-border pb-4 {framed
        ? 'px-5 pt-5 sm:px-6'
        : ''}"
    >
      <!-- Recovery opened from the first screen goes back from its title. -->
      {#if showProviderSetup && !showSetup && !addProviderOpen}
        <BackButton
          label={vault.t(I18N_KEYS.FirstRunBack)}
          testId="login-back-to-get-started"
          onBack={() => {
            vault.cancelKeyringRecovery()
            vault.keyringRecoveryOpen = false
          }}
        />
      {/if}
      <div class="min-w-0 flex-1 space-y-1">
        <h2 class="text-lg font-semibold tracking-tight text-foreground">
          {#if showSentinelCeremony && !showSetup && !showProviderSetup}
            {vault.t(I18N_KEYS.LoginUnlockVault)}
          {:else if driveRecovery}
            {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
          {:else if showSetup}
            {(() => {
              const tArgs: Parameters<typeof vault.t>[0] = {
                key: I18N_KEYS.OnboardingConnectTo,
                replacements: { provider: setupProviderName },
              }
              return vault.t(tArgs)
            })()}
          {:else if addProviderOpen}
            {vault.t(I18N_KEYS.OnboardingAddProvider)}
          {:else if vault.keyringRecoveryActive}
            {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
          {:else}
            {vault.t(I18N_KEYS.OnboardingSetupStorage)}
          {/if}
        </h2>
        {#if isUnlocking}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.LoginUnlocking)}
          </p>
        {:else if showSetup && setupIs('github')}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingGithubDescription)}
          </p>
        {:else if showSetup && setupIs('oauth-file')}
          {#if !driveRecovery}
            <p class="text-sm text-pretty text-muted-foreground">
              {vault.t(I18N_KEYS.AuthStorageSyncSetupDesc)}
            </p>
          {/if}
        {:else if showSetup && setupIs('s3')}
          <!-- The title names the task; the S3 form carries its one line. -->
        {:else if showSetup}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingLocalDescription)}
          </p>
        {:else if addProviderOpen}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingAnotherProvider)}
          </p>
        {/if}
      </div>
    </header>

    <div class="pt-4 {framed ? 'px-5 pb-5 sm:px-6 sm:pb-6' : ''}">
      {#if showSentinelCeremony && !showSetup && !showProviderSetup}
        <SentinelCeremonyPanel
          {vault}
          {isVerifying}
          {isInitializing}
          {...sentinelCeremonyOptionalProps}
        />
      {:else if showSetup}
        {#if vault.remoteVaultChoices.identities.length > 0}
          {#key vault.remoteVaultChoices}
            <RemoteVaultChoice
              {vault}
              busy={isVerifying}
              onApplied={onUnlock}
            />
          {/key}
        {:else if setupView.kind === SetupDraftForm.OAuth}
          <OAuthProviderSetupWizard
            {vault}
            draft={setupView.draft}
            {driveRecovery}
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onUnlock}
            onCreateEmptyDrive={appKind ===
              VaultApplication.UnifiedDevelopment ||
            appKind === VaultApplication.Simple
              ? createFromEmptyDrive
              : false}
          />
        {:else if setupView.kind === SetupDraftForm.Github}
          <GitHubProviderSetupWizard
            {vault}
            draft={setupView.draft}
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onUnlock}
          />
        {:else if setupView.kind === SetupDraftForm.S3}
          <S3ProviderSetupWizard
            {vault}
            idPrefix="login"
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onUnlock}
          />
        {:else if setupView.kind === SetupDraftForm.LocalFolder}
          <LocalFolderProviderSetupWizard
            {vault}
            folder={setupView.draft}
            idPrefix="login"
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onUnlock}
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
      {:else if showProviderSetup}
        <LoginProviderManagement
          {vault}
          addingProvider={addProviderOpen}
          {...providerManagementOptionalProps}
          {onBeginSetup}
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
      {...(showCreateVault || sentinelInvitationRequest.trim()) &&
      !showQrOnboarding
        ? { vaultSetup: vaultSetupPanel }
        : newVaultOpen &&
            (showLocalUnlock || showVaultPicker || identityCardsShown)
          ? { vaultSetup: newVaultPanel }
          : {}}
      vaultSetupOpen={newVaultOpen ||
        Boolean(sentinelInvitationRequest.trim()) ||
        vault.sentinelGenesisPhase === SentinelGenesisPhase.DeliveringShares}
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
        {:else if !showCreateVault && !sentinelInvitationRequest.trim()}
          {#if showAccessSheet && !accessBesideCard}
            {@render accessSheet(true)}
          {/if}
        {/if}
      </div>
    </IdentitiesHub>
  {/snippet}

  {#if showManagementDisclosure}
    {#if confirmedFirstVault}
      <DeviceSetupGuide {vault} step={1}>
        <DeviceSetupVaultCopy
          {vault}
          caption={vault.t(I18N_KEYS.FirstRunGuideCreateOffline)}
        />
        <Button
          disabled={isVerifying || isInitializing}
          data-testid="setup-resume-vault"
          onclick={resumeLocalSetup}
        >
          {vault.t(I18N_KEYS.FirstRunVaultCreate)}
        </Button>
      </DeviceSetupGuide>
    {:else}
      <div
        class="mx-auto grid w-full max-w-[44rem] justify-items-start gap-2 py-4"
      >
        {#if pinPrompt.kind === PinPromptKind.FirstVault}
          {@render cardPinUnlock()}
        {:else}
          <Button
            disabled={isVerifying || isInitializing}
            data-testid="setup-unlock-device"
            onclick={resumeLocalSetup}
          >
            {vault.t(I18N_KEYS.LoginUnlockBtn)}
          </Button>
        {/if}
      </div>
    {/if}
    <div class="mx-auto w-full max-w-[44rem]">
      <button
        type="button"
        class="inline-flex items-center gap-1 py-2 text-sm text-muted-foreground"
        data-testid="setup-manage-vaults"
        aria-expanded={managementOpen}
        aria-controls="login-vault-management"
        onclick={() => (managementOpen = !managementOpen)}
      >
        <ChevronRight
          class="size-4 {managementOpen ? 'rotate-90' : ''}"
          aria-hidden="true"
        />
        {vault.t(I18N_KEYS.FirstRunGuideManageVaults)}
      </button>
    </div>
  {/if}
  <div
    id="login-vault-management"
    hidden={showManagementDisclosure && !managementOpen}
    class={showManagementDisclosure ? 'mx-auto w-full max-w-[44rem]' : ''}
    onfocusin={() => (managementOpen = true)}
  >
    {@render hub()}
  </div>
</div>
