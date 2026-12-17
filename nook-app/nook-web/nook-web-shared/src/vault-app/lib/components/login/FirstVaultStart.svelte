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
  import { Plus, Vault } from '@lucide/svelte'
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
  let optionsOpen = $state(false)
  const nested = $derived(returning || optionsOpen || choosingWordPin)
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
  <section class="welcome device-setup-layout" class:nested data-testid="first-vault-start" {@attach header?.attach}>
    <DeviceSetupArchitecture
      welcome
      {nested}
      {vault}
      target={returning ? SetupDiagramTarget.Others : SetupDiagramTarget.Device}
      {...utilities && !header?.compact ? { utilities } : {}}
    />
    <div class="intent" class:nested data-testid="setup-actions">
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
            bind:optionsOpen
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
        <Button
          variant="setup"
          class="setup-primary-lead flex w-full items-center justify-center gap-2.5 disabled:opacity-50"
          id="first-run-create-keyring-btn"
          data-testid="first-run-create-keyring-btn"
          disabled={isBusy}
          onclick={() => void resume()}
        >
          <Plus size={22} aria-hidden="true" />
          {vault.t(I18N_KEYS.FirstRunCreateMyVault)}
        </Button>
        <div class="mt-3 flex w-full" data-testid="welcome-action-bar">
          {@render openExistingVault()}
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
  .welcome.nested {
    container: setup / inline-size;
    display: flex;
    flex-direction: column;
  }
  .welcome.nested :global(.locations) {
    padding-bottom: 0.5rem;
  }
  .intent.nested {
    width: 100%;
    margin-top: 0;
    padding-top: 0.25rem;
  }
  @media (width < 40rem) {
    .intent {
      width: min(100%, 26rem);
      margin-top: auto;
    }
    .welcome.nested {
      width: min(100%, 26rem);
    }
    .welcome.nested :global(.locations) {
      margin-top: 0.75rem;
    }
    .welcome {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
      padding-bottom: 0.5rem;
    }
  }
</style>
