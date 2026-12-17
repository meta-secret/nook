<script lang="ts">
  import { WelcomeHeader } from './welcome-header.svelte'
  import type { SentinelActionResult } from '$lib/vault/sentinel-genesis'
  import type { EnrollmentCodeUnlock } from '$lib/components/login/login-create-vault-chooser-contract'

  import {
    configured_vault_application,
    DeviceProtectionStatus,
    VaultApplication,
    type StartSentinelGenesisArgs,
  } from '$app-wasm'
  import { KeyringDirectoryLoadKind } from '$lib/components/devices-access/keyring-directory-view'
  import { onDestroy, setContext, untrack } from 'svelte'
  import type { Attachment } from 'svelte/attachments'
  import { focusAfterRender } from '$lib/components/login/focus-after-render'
  import { InviteDestination } from '$lib/components/join/receiver-stage'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
  import LoginGate from '$lib/components/LoginGate.svelte'
  import {
    ExtensionConnectIntentKind,
    type ExtensionConnectIntent,
  } from '$lib/app/route-state'
  import PasskeyAuthOverlay from '$lib/components/PasskeyAuthOverlay.svelte'
  import FirstRunProtectStep from '$lib/components/login/FirstRunProtectStep.svelte'
  import DeviceSetupHub from '$lib/components/login/DeviceSetupHub.svelte'
  import FirstRunStorageStep from '$lib/components/login/FirstRunStorageStep.svelte'
  import FirstRunSyncStep from '$lib/components/login/FirstRunSyncStep.svelte'
  import FirstRunNameStep from '$lib/components/login/FirstRunNameStep.svelte'
  import FirstRunVaultStep from '$lib/components/login/FirstRunVaultStep.svelte'
  import FirstRunJoinStep from '$lib/components/login/FirstRunJoinStep.svelte'
  import FirstRunRecoverStep from '$lib/components/login/FirstRunRecoverStep.svelte'
  import { FirstRunJoinKind } from '$lib/vault/keyring-join-wait'
  import UnlockedKeyringPages from '$lib/components/keyring-control/UnlockedKeyringPages.svelte'
  import { KeyringPages } from '$lib/vault/keyring-pages'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
  import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'
  import type { VaultState } from '$lib/vault.svelte'
  import type { NookKeyringHealth } from '$app-wasm'
  import type { ProviderKind } from '$lib/auth/providers'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'

  const APP_KIND = configured_vault_application()

  // A pending prompt must follow the active focus scope, including on Back.
  const bodyTarget = (): HTMLElement => document.body
  let passkeyTarget = $state.raw(bodyTarget)
  setContext<Attachment<HTMLElement>>(PasskeyAuthOverlay, (target) => {
    passkeyTarget = () => target
    return () => {
      passkeyTarget = bodyTarget
    }
  })

  function beginProviderSetup(kind: ProviderKind): void {
    vault.beginProviderSetup(kind)
  }

  let {
    vault,
    setupRoute = false,
    showAccessGate,
    existingVaultNeedsDeviceUnlock,
    showPasskeyOverlay,
    sentinelInvitationRequest,
    sentinelParticipantResponsePending,
    sentinelParticipantResponse,
    sentinelOnboardingPackage,
    onUnlock,
    onUnlockOnCard,
    onUseEnrollmentCode,
    onAcceptSentinelOnboardingPackage,
    onSentinelUnlocked,
    onCreateDeviceVault,
    onStartSentinelGenesis,
    onCreateSentinelParticipantKey,
    onCreateSentinelParticipantResponse,
    onDismissPasskey,
    keyringHealth,
    extensionConnectRequest = { kind: ExtensionConnectIntentKind.Absent },
    onFinishExtensionConnect = () => {},
  }: {
    vault: VaultState
    setupRoute?: boolean
    showAccessGate: boolean
    existingVaultNeedsDeviceUnlock: boolean
    showPasskeyOverlay: boolean
    sentinelInvitationRequest: string
    sentinelParticipantResponsePending: boolean
    sentinelParticipantResponse: string
    sentinelOnboardingPackage: string
    onUnlock: () => Promise<void>
    /** Unlock a vault from its keyring card; its device key unlocks there. */
    onUnlockOnCard: () => Promise<void>
    onUseEnrollmentCode: (args: EnrollmentCodeUnlock) => Promise<void>
    onAcceptSentinelOnboardingPackage: (packageJson: string) => Promise<void>
    onSentinelUnlocked: () => void
    onCreateDeviceVault: (label: string) => Promise<void>
    onStartSentinelGenesis: (args: StartSentinelGenesisArgs) => Promise<boolean>
    onCreateSentinelParticipantKey: () => Promise<SentinelActionResult<string>>
    onCreateSentinelParticipantResponse: (
      requestPayload: string,
    ) => Promise<SentinelActionResult<string>>
    onDismissPasskey: () => void
    /** How the keyring is protected; its unlocked card offers the
     * checklist here too, before any vault is open. */
    keyringHealth?: NookKeyringHealth
    /** A browser extension asking to connect while no vault is open. */
    extensionConnectRequest?: ExtensionConnectIntent
    /** The connection was approved or declined from the keyring's card. */
    onFinishExtensionConnect?: (outcome: ExtensionConsentCloseOutcome) => void
  } = $props()

  // Keep the returning screen when backup recovery or a pasted invitation
  // takes the place of the login chooser.
  let guidedLockVisible = $state(false)
  let returning = $state(false)
  const appVersion = '0.1.0'

  function directInviteDestination(): InviteDestination {
    if (returning) return InviteDestination.Chooser
    if (
      APP_KIND === VaultApplication.Sentinel ||
      vault.isAuthenticated ||
      vault.localVaultPresent ||
      vault.localVaults.length
    ) return InviteDestination.Workspace
    if (vault.keyringDirectory.kind === KeyringDirectoryLoadKind.Ready)
      return vault.keyringDirectory.view.keyrings.length === 0
        ? InviteDestination.Chooser
        : InviteDestination.Workspace
    if (vault.deviceProtectionStatus === DeviceProtectionStatus.Missing)
      return InviteDestination.Chooser
    // A protected browser with an unread directory may hold a vaultless keyring.
    return InviteDestination.Pending
  }

  // Keep the invite's origin when new protection reloads the local directory.
  type InviteExit = {
    code: string
    destination: Exclude<InviteDestination, InviteDestination.Pending>
  }
  let inviteExit = $state.raw<InviteExit | false>(false)
  const inviteDestination = $derived(inviteExit ? inviteExit.destination : directInviteDestination())
  $effect.pre(() => {
    if (!vault.enrollmentFromUrlPending) inviteExit = false
    else if (!vault.isInitializing && (!inviteExit || inviteExit.code !== vault.prefillEnrollmentCode)) {
      const destination = directInviteDestination()
      if (destination !== InviteDestination.Pending)
        inviteExit = { code: vault.prefillEnrollmentCode, destination }
    }
  })
  function returnFromInvite(): Promise<void> {
    returning = true
    return focusAfterRender('welcome-invite-route')
  }

  function sentinelInvitationOpen(): boolean {
    return sentinelInvitationRequest.trim().length > 0
  }

  /** A first vault waiting for its passkey shows the guided step in place. */
  const firstRunProtectionRequested = $derived(
    vault.firstRun === FirstRunStage.Protect &&
      (showPasskeyOverlay || Boolean(vault.firstRunEmptyDriveToken)),
  )

  const showFirstRunProtect = $derived(
    firstRunProtectionRequested && !vault.enrollmentFromUrlPending,
  )

  function leaveFirstRunProtect(): void {
    vault.dismissError()
    new FirstRunActions(vault).leaveProtection()
    onDismissPasskey()
    void focusAfterRender(
      vault.deviceProtectionStatus === DeviceProtectionStatus.Missing
        ? 'device-protection-setup-btn'
        : 'first-run-create-keyring-btn',
    )
  }

  // Back is a presentation choice for this route and unlocked session only.
  let welcomeOrigin: { epoch: number; section: WorkspaceSection; setup: boolean } | false = false
  $effect.pre(() => {
    if (vault.firstRun !== FirstRunStage.Welcome) {
      welcomeOrigin = false
      return
    }
    const epoch = vault.sessionEpoch
    const section = vault.workspaceSection
    if (!welcomeOrigin) welcomeOrigin = { epoch, section, setup: setupRoute }
    if (
      !vault.deviceProtectionReady || vault.isAuthenticated ||
      welcomeOrigin.epoch !== epoch || welcomeOrigin.section !== section ||
      welcomeOrigin.setup !== setupRoute ||
      extensionConnectRequest.kind !== ExtensionConnectIntentKind.Absent
    ) vault.firstRun = FirstRunStage.Off
  })

  const header = WelcomeHeader.current()

  /** The first vault stays here until its name and local catalog are saved,
   * including the interval after its manager has unlocked. */
  const firstRunSetup = $derived(
    vault.firstRun === FirstRunStage.Vault ||
      vault.firstRun === FirstRunStage.Discover ||
      vault.firstRun === FirstRunStage.LocalVault ||
      (!vault.isAuthenticated &&
        (vault.firstRun === FirstRunStage.Storage ||
          vault.firstRun === FirstRunStage.Sync ||
          vault.firstRun === FirstRunStage.Name ||
          vault.firstRun === FirstRunStage.Joining)),
  )

  /** A keyring unlocked without a vault opened one of its pages. */
  const keyringPages = new KeyringPages(untrack(() => vault))

  const startupWithoutManager = $derived(!vault.hasManager && !vault.isInitializing)

  function keyringTransitionPending(): boolean {
    return vault.keyringTransitionPending
  }

  onDestroy(() => {
    if (vault.firstRun === FirstRunStage.Welcome) vault.firstRun = FirstRunStage.Off
    vault.clearPendingDriveInvite()
    if (vault.isAuthenticated) {
      vault.keyringTransitionPending = false
      vault.keyringPage = WorkspaceSection.Keyrings
    }
  })
</script>

<div class="space-y-6">
  {#if showAccessGate || startupWithoutManager || vault.errorMsg || sentinelInvitationOpen() || keyringTransitionPending()}
    {#if vault.enrollmentFromUrlPending}
      {#key vault.prefillEnrollmentCode}
        {#key vault.deviceProtectionReady ? vault.sessionEpoch : 'locked'}
          <JoinThisDevice
            {vault}
            fromLink
            {...inviteDestination === InviteDestination.Chooser ? { onBack: returnFromInvite } : {}}
            code={vault.prefillEnrollmentCode}
            isVerifying={vault.isVerifying}
            {onUseEnrollmentCode}
          />
        {/key}
      {/key}
    {:else if showFirstRunProtect}
      <FirstRunProtectStep {vault} onBack={leaveFirstRunProtect} />
    {:else if firstRunSetup}
      {#if vault.firstRun === FirstRunStage.Storage || vault.firstRun === FirstRunStage.LocalVault}
        {#key vault.sessionEpoch}
          {#key vault.deviceId}
            <FirstRunStorageStep {vault} />
          {/key}
        {/key}
      {:else if vault.firstRun === FirstRunStage.Discover}
        <DeviceSetupHub
          {vault}
          freshDiscovery
          vaultName=""
          keyringName=""
          onBackToStorage={() => {
            vault.firstRun = FirstRunStage.Storage
            void focusAfterRender('setup-start-cloud')
          }}
          onOpenVault={() => vault.openSection(WorkspaceSection.Vault)}
          onManageAccounts={() => vault.openSection(WorkspaceSection.Sync)}
        />
      {:else if vault.firstRun === FirstRunStage.Sync}
        <FirstRunSyncStep {vault} />
      {:else if vault.firstRun === FirstRunStage.Name}
        <div class="setup-page setup-name contents" {@attach header?.attach}>
          <FirstRunNameStep {vault} />
        </div>
      {:else if vault.firstRun === FirstRunStage.Vault}
        <FirstRunVaultStep {vault} />
      {:else if vault.firstRunJoin.kind === FirstRunJoinKind.Recovering}
        <FirstRunRecoverStep {vault} join={vault.firstRunJoin.join} />
      {:else}
        <FirstRunJoinStep {vault} />
      {/if}
    {:else if keyringPages.pageShown}
      <UnlockedKeyringPages {vault} />
    {:else if vault.providersLoaded || existingVaultNeedsDeviceUnlock || sentinelInvitationOpen() || keyringTransitionPending() || (vault.hasManager && !vault.isInitializing)}
      <LoginGate
        bind:returning
        {setupRoute}
        onLockScreen={(shown: boolean) => { guidedLockVisible = shown }}
        {vault}
        appKind={APP_KIND}
        loginSetup={vault.loginSetup}
        addProviderOpen={vault.addProviderOpen}
        isVerifying={vault.isVerifying}
        isInitializing={vault.isInitializing}
        deviceAuthorizationPending={existingVaultNeedsDeviceUnlock}
        {onUnlock}
        {onUnlockOnCard}
        {...keyringHealth ? { keyringHealth } : {}}
        onCancelAddProvider={() => vault.cancelAddProvider()}
        onBeginSetup={beginProviderSetup}
        onCancelSetup={() => vault.cancelProviderSetup()}
        {onUseEnrollmentCode}
        prefillEnrollmentCode={vault.prefillEnrollmentCode}
        enrollmentFromUrlPending={vault.enrollmentFromUrlPending}
        {sentinelInvitationRequest}
        {sentinelParticipantResponsePending}
        {sentinelParticipantResponse}
        {sentinelOnboardingPackage}
        {onAcceptSentinelOnboardingPackage}
        {onSentinelUnlocked}
        {onCreateDeviceVault}
        {extensionConnectRequest}
        {onFinishExtensionConnect}
        {onStartSentinelGenesis}
        onCreateSentinelGenesisPublicKeyAnnouncement={onCreateSentinelParticipantKey}
        onCreateSentinelGenesisParticipantResponse={onCreateSentinelParticipantResponse}
      />
    {:else if startupWithoutManager}
      <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />
    {/if}
    <VaultStatusBar
      {vault}
      lastSync={vault.lastSync}
      isSyncing={vault.isSyncActivityVisible}
      successMsg={guidedLockVisible ? '' : vault.successMsg}
      errorMsg={showFirstRunProtect || guidedLockVisible ? '' : vault.errorMsg}
      {appVersion}
      label="Nook"
      showSyncStatus={false}
      showStorageIcon={false}
      variant={VaultStatusBarVariant.Quiet}
      onDismissSuccess={() => vault.dismissSuccess()}
      onDismissError={() => vault.dismissError()}
    />
    {#if showPasskeyOverlay && !firstRunProtectionRequested}
      <PasskeyAuthOverlay
        {vault}
        getTarget={passkeyTarget}
        onDismiss={onDismissPasskey}
      />
    {/if}
  {/if}
</div>
