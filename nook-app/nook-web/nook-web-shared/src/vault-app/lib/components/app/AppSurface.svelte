<script lang="ts">
  import {
    WorkspaceHistoryMethod,
    WorkspaceLocation,
    WorkspacePath,
    WorkspaceRoute,
    WorkspaceRouteLookupKind,
  } from '$lib/app/workspace-route'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { untrack, type ComponentProps } from 'svelte'
  import { GuidedKeyringInviteActions } from '$lib/vault/guided-keyring-invite'
  import type { VaultState } from '$lib/vault.svelte'
  import type { ExtensionConsentCloseOutcome } from '$lib/components/extension-connect-consent-outcome'
  import { ColorMode } from '$lib/app/theme'
  import {
    ExtensionConnectIntentKind,
    LegalRouteKind,
    type ExtensionConnectIntent,
    type LegalRoute,
  } from '$lib/app/route-state'
  import LegalDocumentPage from '$lib/components/LegalDocumentPage.svelte'
  import LogsPage from '$lib/components/LogsPage.svelte'
  import AppLogsApiPage from '$lib/components/AppLogsApiPage.svelte'
  import AppHelpWorkspace from '$lib/components/app/AppHelpWorkspace.svelte'
  import AccessCheckPage from '$lib/components/access-check/AccessCheckPage.svelte'
  import VaultDialogs from './VaultDialogs.svelte'
  import AppPersistentChrome from '$lib/components/app/AppPersistentChrome.svelte'
  import InvalidExtensionConnectWorkspace from '$lib/components/app/InvalidExtensionConnectWorkspace.svelte'
  import SimpleReleasesPage from './SimpleReleasesPage.svelte'
  import { MobileShellPresence, type MobileShellTheme } from '../mobile-shell/mobile-shell-presence.svelte'
  import { WelcomeHeader } from './welcome-header.svelte'
  import AppHeader from '$lib/components/app/AppHeader.svelte'
  import AuthenticatedVaultWorkspace from '$lib/components/app/AuthenticatedVaultWorkspace.svelte'
  import ReceiverOfflineCopy from '$lib/components/join/ReceiverOfflineCopy.svelte'
  import VaultAccessGate from '$lib/components/app/VaultAccessGate.svelte'
  import GuidedKeyringInviteStep from '$lib/components/login/GuidedKeyringInviteStep.svelte'
  import GuidedKeyringJoinStep from '$lib/components/login/GuidedKeyringJoinStep.svelte'
  import NewKeyringFlow from '$lib/components/keyrings/NewKeyringFlow.svelte'
  import { NewKeyringStage } from '$lib/vault/state/ui.svelte'
  import { extensionConnectProgress } from '$lib/extension/connect-progress'
  import {
    ExtensionConnectPageReportKind,
    ExtensionConnectPageSteps,
    type ExtensionConnectPageView,
  } from '$lib/components/extension-connect-progress-steps'

  type AccessGateProps = ComponentProps<typeof VaultAccessGate>
  type AuthenticatedWorkspaceProps = ComponentProps<
    typeof AuthenticatedVaultWorkspace
  >

  let {
    vault,
    releasesPage,
    appLogsPage,
    colorMode,
    shellWidth,
    shellSpacing,
    legalPageState,
    logsPage,
    extensionConnectRoute,
    appVersion,
    extensionConnectRequestState,
    preserveAccessGate,
    accessGateProps,
    authenticatedWorkspaceProps,
    onNavigateHome,
    onToggleColorMode,
    onFinishExtensionConnect,
  }: {
    vault: VaultState
    releasesPage: boolean
    appLogsPage: boolean
    colorMode: ColorMode
    shellWidth: string
    shellSpacing: string
    legalPageState: LegalRoute
    logsPage: boolean
    extensionConnectRoute: boolean
    appVersion: string
    extensionConnectRequestState: ExtensionConnectIntent
    preserveAccessGate: boolean
    accessGateProps: AccessGateProps
    authenticatedWorkspaceProps: AuthenticatedWorkspaceProps
    onNavigateHome: () => void
    onToggleColorMode: () => void
    onFinishExtensionConnect: (outcome: ExtensionConsentCloseOutcome) => void
  } = $props()

  const theme: MobileShellTheme = {
    colorMode: () => colorMode,
    toggle: () => onToggleColorMode(),
  }
  const phone = MobileShellPresence.install(theme)
  const welcomeHeader = WelcomeHeader.install()
  const keyringInvite = $derived(new GuidedKeyringInviteActions(vault))
  function restoreSetupStep(): void {
    if (
      !vault.hasManager ||
      vault.isInitializing ||
      extensionConnectRoute ||
      vault.enrollmentFromUrlPending
    ) return
    const route = new WorkspacePath(window.location.pathname).route
    if (
      vault.deviceKeyMissing &&
      route.kind === WorkspaceRouteLookupKind.Workspace &&
      route.route === WorkspaceRoute.Setup &&
      new URLSearchParams(window.location.search).has('step')
    ) {
      const reset = new WorkspaceLocation(WorkspaceRoute.Setup).navigate(WorkspaceHistoryMethod.Replace)
      if (reset.isErr()) vault.errorMsg = vault.t(reset.error.translationKey)
      return
    }
    void keyringInvite.restore()
  }
  $effect(() => {
    if (vault.hasManager && !vault.isInitializing) untrack(restoreSetupStep)
  })

  /** The connect route of a valid request opens the port to the extension
   * once; leaving the route closes it. */
  $effect(() => {
    switch (extensionConnectRequestState.kind) {
      case ExtensionConnectIntentKind.Requested: {
        switch (extensionConnectRoute) {
          case false:
            return
          case true:
            break
        }
        // The connect route's request names the side panel that follows it.
        const { request } = extensionConnectRequestState
        const progressBegin: Parameters<
          typeof extensionConnectProgress.begin
        >[0] = {
          extensionRuntimeId: request.extensionRuntimeId,
          follow: request.follow,
        }
        extensionConnectProgress.begin(progressBegin)
        return
      }
      case ExtensionConnectIntentKind.Absent:
        extensionConnectProgress.end()
    }
  })

  /** Before a vault is open, the access gate's step: unlock the keyring
   * to connect, or create or join (the consent reports its own). */
  $effect(() => {
    const view: ExtensionConnectPageView = {
      connectRoute: extensionConnectRoute,
      intent: extensionConnectRequestState.kind,
      preserveAccessGate,
      localVaultCount: vault.localVaults.length,
      vault,
    }
    const report = ExtensionConnectPageSteps.page(view)
    switch (report.kind) {
      case ExtensionConnectPageReportKind.Silent:
        return
      case ExtensionConnectPageReportKind.Report:
        extensionConnectProgress.report(report.step)
    }
  })
</script>

<svelte:window onpopstate={restoreSetupStep} />

{#if releasesPage}
  <SimpleReleasesPage embedded {colorMode} />
{/if}
{#if appLogsPage}
  <AppLogsApiPage />
{:else}
  <main
    class="nk-stage min-h-svh min-w-0 max-w-full overflow-x-clip bg-background text-foreground"
    hidden={releasesPage}
    inert={releasesPage}
    class:phone-welcome={welcomeHeader.compact}
    class:dark={colorMode === ColorMode.Dark}
  >
    {#if !phone.shown}
      <AppHeader
        {vault}
        {colorMode}
        {shellWidth}
        legalPageOpen={legalPageState.kind === LegalRouteKind.Legal}
        {logsPage}
        {extensionConnectRoute}
        workspaceAvailable={!preserveAccessGate &&
          !vault.receivedVaultAccess &&
          !vault.guidedKeyringJoin &&
          !vault.guidedKeyringInvite}
        {onNavigateHome}
        {onToggleColorMode}
      />
    {/if}
    <div
      class={phone.shown ? 'flex min-h-svh min-w-0 flex-col' : `app-shell-content mx-auto px-4 sm:px-6 ${shellWidth} ${shellSpacing}`}
      hidden={welcomeHeader.returningToolsOpen}
      inert={welcomeHeader.returningToolsOpen}
      data-testid="app-shell-content"
      data-page-content
    >
      <VaultDialogs {vault} />
      {#if logsPage}
        <LogsPage {vault} onClose={onNavigateHome} />
      {:else if legalPageState.kind === LegalRouteKind.Legal}
        <LegalDocumentPage
          {vault}
          pageId={legalPageState.page}
          onClose={onNavigateHome}
        />
      {:else if vault.helpOpen}
        <AppHelpWorkspace {vault} {appVersion} />
      {:else if vault.accessCheckOpen}
        <AccessCheckPage
          {vault}
          onClose={() => new VaultWorkspaceActions(vault).closeAccessCheck()}
        />
      {:else if extensionConnectRoute && extensionConnectRequestState.kind === ExtensionConnectIntentKind.Absent}
        <InvalidExtensionConnectWorkspace {vault} onClose={onNavigateHome} />
      {:else if vault.newKeyring !== NewKeyringStage.Off}
        <NewKeyringFlow {vault} />
      {:else if vault.guidedKeyringJoin && vault.deviceProtectionReady && vault.guidedKeyringJoin.epoch === vault.sessionEpoch && vault.guidedKeyringJoin.deviceId === vault.deviceId}
        <GuidedKeyringJoinStep {vault} step={vault.guidedKeyringJoin} />
      {:else if vault.guidedKeyringInvite && !extensionConnectRoute && !vault.enrollmentFromUrlPending}
        <GuidedKeyringInviteStep {vault} step={vault.guidedKeyringInvite} />
      {:else if vault.receivedVaultAccess && vault.deviceProtectionReady}
        <ReceiverOfflineCopy {vault} received={vault.receivedVaultAccess} />
      {:else if !vault.isAuthenticated || preserveAccessGate}
        <VaultAccessGate
          {...accessGateProps}
          extensionConnectRequest={extensionConnectRequestState}
          {onFinishExtensionConnect}
        />
      {:else if vault.isAuthenticated}
        <!-- A connecting extension is approved beside the keyring's card. -->
        <AuthenticatedVaultWorkspace
          {...authenticatedWorkspaceProps}
          extensionConnectRequest={extensionConnectRequestState}
          {onFinishExtensionConnect}
        />
      {/if}
    </div>

    <AppPersistentChrome
      {vault}
      showFooter={!phone.shown && !welcomeHeader.compact &&
        legalPageState.kind === LegalRouteKind.Application &&
        !logsPage &&
        !extensionConnectRoute}
    />
  </main>
{/if}
