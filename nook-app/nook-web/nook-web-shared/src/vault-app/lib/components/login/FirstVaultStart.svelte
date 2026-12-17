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
  import { ArrowLeft, ArrowRight, ChevronRight, Vault } from '@lucide/svelte'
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

  async function showExistingVault(existing: boolean): Promise<void> {
    if (intentLocked) return
    returning = existing
    await focusAfterRender(existing ? 'welcome-returning-heading' : 'welcome-returning')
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

{#snippet openExistingVault()}
  <Button
    variant="plain"
    id="welcome-returning"
    data-testid="welcome-returning"
    class="grid min-h-14 w-full grid-cols-[1.25rem_1fr_1.25rem] items-center gap-2 border border-input px-3 py-2 font-medium hover:bg-accent disabled:opacity-50"
    disabled={intentLocked}
    onclick={() => void showExistingVault(true)}
  >
    <Vault size={20} aria-hidden="true" />
    <span>{vault.t(I18N_KEYS.FirstRunOpenExistingVault)}</span>
    <ChevronRight size={18} aria-hidden="true" />
  </Button>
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
    <DeviceSetupArchitecture welcome {vault} {...utilities && !header?.compact ? { utilities } : {}} />
    <div class="intent" data-testid="setup-actions">
      {#if returning}
        <h2 id="welcome-returning-heading" tabindex="-1" class="mb-2 text-center text-xl font-semibold">
          {vault.t(I18N_KEYS.FirstRunOpenExistingVault)}
        </h2>
        {#if onUseEnrollmentCode}
          <p class="mb-3 text-center text-sm text-balance text-muted-foreground">
            {vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}
          </p>
        {/if}
        <ReturningVaultRoutes
          {vault}
          {isBusy}
          {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
          onRecover={onConnectStorage}
        />
        <Button
          variant="ghost"
          class="mt-2 min-h-11 w-full"
          data-testid="welcome-returning-back"
          disabled={intentLocked}
          onclick={() => void showExistingVault(false)}
        >
          <ArrowLeft aria-hidden="true" />
          {vault.t(I18N_KEYS.CommonBack)}
        </Button>
      {:else if deviceKeySetupNeeded(vault.deviceProtectionStatus)}
        <div {@attach showProtection}>
          <DeviceProtectionGate
            {vault}
            frame={DeviceProtectionGateFrame.FirstRun}
            creationOnly={false}
            initializeSession={true}
            recoveryAppId={vault.deviceId}
            welcome
            {openExistingVault}
            bind:choosingWordPin
            onBeforeProtectionAction={() => {
              protectionEpoch = vault.sessionEpoch
              protecting = true
            }}
            onProtectionActionSettled={() => { protecting = false }}
            onProtectionReady={finishProtection}
          />
        </div>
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
