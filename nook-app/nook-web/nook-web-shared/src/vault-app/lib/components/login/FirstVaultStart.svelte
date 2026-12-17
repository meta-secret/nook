<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { SetupDiagramTarget } from './setup-detail'
  import { Button } from '$lib/components/ui/button'
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import type { Snippet } from 'svelte'
  import WelcomeActionPanel from './WelcomeActionPanel.svelte'
  import DeviceProtectionGate from '../DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '../device-protection-gate-state'
  import { deviceKeySetupNeeded } from '$lib/vault/device-key-unlock'
  import { GuidedSetupCatalog } from './login-unlock-state'
  import { focusAfterRender } from './focus-after-render'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { ArrowRight, Vault } from '@lucide/svelte'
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

  let choosingWordPin = $state(false)
  let protecting = $state(false)
  const intentLocked = $derived(isBusy || isVerifying || protecting || choosingWordPin)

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
    if (vault.firstRun !== FirstRunStage.Welcome)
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
    returning = false
    enterSetup()
    if (new GuidedSetupCatalog(vault).canReturnToWelcome) {
      vault.firstRun = FirstRunStage.Storage
      return
    }
    vault.firstRun = FirstRunStage.Protect
    await onCreate(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
  }
</script>

{#snippet openExistingVault()}
  <WelcomeActionPanel
    {vault}
    id="welcome-existing-routes"
    launcher="welcome-returning"
    label={vault.t(I18N_KEYS.FirstRunOpenVault)}
    title={vault.t(I18N_KEYS.FirstRunOpenYourVault)}
    bind:open={returning}
    disabled={intentLocked}
  >
    {#snippet icon()}<Vault size={18} aria-hidden="true" />{/snippet}
    <ReturningVaultRoutes
      {vault}
      isBusy={intentLocked}
      {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
      onRecover={onConnectStorage}
    />
  </WelcomeActionPanel>
{/snippet}

{#if joining && onUseEnrollmentCode}
  <JoinThisDevice
    {vault}
    {isVerifying}
    {onUseEnrollmentCode}
    onBack={returnFromInvite}
  />
{:else}
  <section class="welcome device-setup-layout" data-testid="first-vault-start" {@attach header?.attach}>
    <DeviceSetupArchitecture
      welcome
      {vault}
      target={returning ? SetupDiagramTarget.Others : SetupDiagramTarget.Device}
      {...utilities && !header?.compact ? { utilities } : {}}
    />
    <div class="intent" data-testid="setup-actions">
      {#if deviceKeySetupNeeded(vault.deviceProtectionStatus)}
        <div {@attach showProtection}>
          <DeviceProtectionGate
            {vault}
            frame={DeviceProtectionGateFrame.FirstRun}
            creationOnly={false}
            initializeSession={true}
            recoveryAppId={vault.deviceId}
            welcome
            {openExistingVault}
            {returning}
            bind:choosingWordPin
            onBeforeProtectionAction={() => {
              returning = false
              protectionEpoch = vault.sessionEpoch
              protecting = true
            }}
            onProtectionActionSettled={() => { protecting = false }}
            onProtectionReady={finishProtection}
          />
        </div>
      {:else if returning}
        {@render openExistingVault()}
      {:else}
        <p id="create-vault-hint" class="mt-4 text-center text-sm text-muted-foreground">
          {vault.t(I18N_KEYS.FirstRunFirstDevicePath)}
        </p>
        <div class="mt-3 flex flex-wrap justify-center gap-3">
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
          <div class="flex w-full">{@render openExistingVault()}</div>
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-bottom: 2rem;
  }
  .intent {
    width: min(100%, 24rem);
    margin: 1rem auto 0;
  }
  @media (width < 40rem) {
    .intent {
      width: min(100%, 26rem);
      margin-top: auto;
    }
    .welcome {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
      padding-bottom: 0.5rem;
    }
  }
</style>
