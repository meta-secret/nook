<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import type { Snippet } from 'svelte'
  import DeviceProtectionGate from '../DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '../device-protection-gate-state'
  import { deviceKeySetupNeeded } from '$lib/vault/device-key-unlock'
  import { GuidedSetupCatalog } from './login-unlock-state'
  import { focusAfterRender } from './focus-after-render'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { ArrowRight, ChevronRight } from '@lucide/svelte'
  import ReturningVaultRoutes from './ReturningVaultRoutes.svelte'
  import DeviceSetupArchitecture from './DeviceSetupArchitecture.svelte'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import type { EnrollmentCodeUnlock } from './login-create-vault-chooser-contract'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    WorkspacePath,
    WorkspaceRoute,
    WorkspaceRouteLookupKind,
  } from '$lib/app/workspace-route'
  import {
    FirstRunExtensionStage,
    FirstRunStage,
    WorkspaceSection,
  } from '$lib/vault/state/ui.svelte'

  let {
    utilities,
    vault,
    isBusy,
    isVerifying,
    returning = $bindable(false),
    expanded = $bindable(false),
    onCreate,
    onLockScreen,
    onConnectStorage,
    onUseEnrollmentCode,
  }: {
    utilities?: Snippet
    vault: VaultState
    isBusy: boolean
    isVerifying: boolean
    returning?: boolean
    expanded?: boolean
    onLockScreen?: (visible: boolean) => void
    onCreate: (label: string) => void | Promise<void>
    onConnectStorage: () => void
    /** Present when this app can join a keyring with an enrollment code. */
    onUseEnrollmentCode?: (code: EnrollmentCodeUnlock) => void | Promise<void>
  } = $props()

  const header = WelcomeHeader.current()

  /** Joining a keyring this person already has replaces the screen. */
  let joining = $state(false)

  // The gate owns the inline alert while these controls are mounted.
  function showProtection(): () => void {
    onLockScreen?.(true)
    return () => onLockScreen?.(false)
  }

  async function showReturning(): Promise<void> {
    returning = true
    await focusAfterRender('returning-user-heading')
  }

  async function returnToWelcome(): Promise<void> {
    expanded = true
    returning = false
    await focusAfterRender('welcome-returning')
  }

  async function showInvite(): Promise<void> {
    joining = true
    await focusAfterRender('join-route-heading')
  }

  async function returnFromInvite(): Promise<void> {
    joining = false
    await focusAfterRender('welcome-invite-route')
  }

  function enterSetup(): void {
    const entry = new WorkspacePath(window.location.pathname).route
    if (
      entry.kind === WorkspaceRouteLookupKind.Workspace &&
      (entry.route === WorkspaceRoute.Vault ||
        entry.route === WorkspaceRoute.Keyrings)
    ) {
      vault.openSection(WorkspaceSection.Setup)
    }
    vault.firstRunExtension = FirstRunExtensionStage.Offered
  }

  // Stay on welcome until a user-initiated ceremony succeeds. A dismissed
  // picker leaves no queued creation for a later unlock to complete.
  let protectionEpoch: number
  function finishProtection(): void {
    if (
      vault.sessionEpoch !== protectionEpoch ||
      !vault.deviceProtectionReady ||
      vault.enrollmentFromUrlPending ||
      vault.firstRun !== FirstRunStage.Off
    ) return
    enterSetup()
    vault.firstRun = FirstRunStage.Protect
    void onCreate(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
  }

  async function resume(): Promise<void> {
    if (isBusy) return
    enterSetup()
    if (vault.deviceProtectionReady && new GuidedSetupCatalog(vault).provisional) {
      vault.firstRun = FirstRunStage.Storage
      return
    }
    vault.firstRun = FirstRunStage.Protect
    await onCreate(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
  }
</script>

{#if joining && onUseEnrollmentCode}
  <JoinThisDevice
    {vault}
    {isVerifying}
    {onUseEnrollmentCode}
    onBack={returnFromInvite}
  />
{:else if returning}
  <ReturningVaultRoutes
    {vault}
    {isBusy}
    onBack={returnToWelcome}
    {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
    onRecover={onConnectStorage}
  />
{:else}
  <section class="welcome device-setup-layout" data-testid="first-vault-start" {@attach header?.attach}>
    <DeviceSetupArchitecture welcome {vault} {...utilities && !header?.compact ? { utilities } : {}} />
    {#if deviceKeySetupNeeded(vault.deviceProtectionStatus)}
      <div data-testid="setup-actions" {@attach showProtection}>
        <DeviceProtectionGate
          {vault}
          frame={DeviceProtectionGateFrame.FirstRun}
          creationOnly={false}
          initializeSession={true}
          recoveryAppId={vault.deviceId}
          onBeforeProtectionAction={() => { protectionEpoch = vault.sessionEpoch }}
          onProtectionReady={finishProtection}
          onWelcomeReturning={showReturning}
          bind:expanded
        />
      </div>
    {:else}
      <p id="create-vault-hint" class="mt-4 text-center text-sm text-muted-foreground">
        {vault.t(I18N_KEYS.FirstRunFirstDevicePath)}
      </p>
      <span hidden id="open-vault-hint">{vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}</span>
      <div class="mt-3 flex flex-wrap justify-center gap-3" data-testid="setup-actions">
        <Button
          class="h-auto min-h-11 max-w-full whitespace-normal"
          id="first-run-create-keyring-btn"
          data-testid="first-run-create-keyring-btn"
          aria-labelledby="create-vault-label"
          aria-describedby="create-vault-hint"
          disabled={isBusy}
          onclick={() => void resume()}
        >
          <span id="create-vault-label">{vault.t(I18N_KEYS.FirstRunCreate)}</span>
          <ArrowRight aria-hidden="true" />
        </Button>
        <Button
          variant="outline"
          class="h-auto min-h-11 max-w-full whitespace-normal"
          id="welcome-returning"
          data-testid="welcome-returning"
          aria-labelledby="open-vault-label"
          aria-describedby="open-vault-hint"
          disabled={isBusy}
          onclick={showReturning}
        >
          <span id="open-vault-label">{vault.t(I18N_KEYS.FirstRunAlreadyUseNook)}</span>
          <ChevronRight aria-hidden="true" />
        </Button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-bottom: 2rem;
  }
  @media (width < 40rem) {
    .welcome {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
      padding-bottom: 1rem;
    }
  }
</style>
