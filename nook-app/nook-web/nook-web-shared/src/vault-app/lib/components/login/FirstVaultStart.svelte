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
  import { ArrowRight } from '@lucide/svelte'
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

  function selectIntent(existing: boolean): void {
    if (!intentLocked) returning = existing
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
{:else}
  <section class="welcome device-setup-layout" data-testid="first-vault-start" {@attach header?.attach}>
    <DeviceSetupArchitecture welcome {vault} {...utilities && !header?.compact ? { utilities } : {}} />
    <div class="intent" data-testid="setup-actions">
      <div class="selector">
        <Button
          variant="plain"
          class="segment"
          data-testid="welcome-new"
          aria-pressed={!returning}
          disabled={intentLocked}
          onclick={() => selectIntent(false)}
        >
          {vault.t(I18N_KEYS.FirstRunNewVault)}
        </Button>
        <Button
          variant="plain"
          class="segment"
          data-testid="welcome-returning"
          aria-pressed={returning}
          aria-describedby={onUseEnrollmentCode ? 'open-vault-hint' : undefined}
          disabled={intentLocked}
          onclick={() => selectIntent(true)}
        >
          {vault.t(I18N_KEYS.FirstRunExistingVault)}
        </Button>
      </div>

      <div class="choices">
        {#if onUseEnrollmentCode}
          <p id="open-vault-hint" hidden={!returning} class="mb-3 text-center text-sm text-balance text-muted-foreground">
            {vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}
          </p>
        {/if}
        {#if returning}
          <ReturningVaultRoutes
            {vault}
            {isBusy}
            {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
            onRecover={onConnectStorage}
          />
        {:else if deviceKeySetupNeeded(vault.deviceProtectionStatus)}
          <div {@attach showProtection}>
            <DeviceProtectionGate
              {vault}
              frame={DeviceProtectionGateFrame.FirstRun}
              creationOnly={false}
              initializeSession={true}
              recoveryAppId={vault.deviceId}
              welcome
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
          </div>
        {/if}
      </div>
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
  .selector {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    padding: 3px;
    border: 1px solid var(--setup-rule);
    background: var(--recess);
    border-radius: 0.75rem;
  }
  .selector :global(.segment) {
    min-height: 2.75rem;
    padding: 0.375rem 0.5rem;
    border-radius: 0.5rem;
    color: var(--setup-quiet);
    font-size: 0.9375rem;
    font-weight: 550;
    line-height: 1.25;
    overflow-wrap: anywhere;
  }
  .selector :global(.segment[aria-pressed='true']) {
    background: linear-gradient(var(--setup-signal) 0 0) center bottom 4px / 2.5rem 3px
      no-repeat var(--card);
    color: var(--setup-ink);
    box-shadow: 0 1px 4px rgb(0 0 0 / 12%), inset 0 0 0 1px var(--setup-rule);
  }
  .selector :global(.segment:enabled:hover) {
    color: var(--setup-ink);
  }
  .selector :global(.segment:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: -2px;
  }
  .selector :global(.segment:disabled) {
    opacity: 0.65;
  }
  .choices {
    margin-top: 1rem;
    min-height: 10rem;
  }
  @media (width < 40rem) {
    /* Size the diagram independently of the selected panel. Expanded controls
       and long translations grow the document below the selector. */
    .welcome > :global(figure.compact) {
      flex: 0 0 auto;
      min-height: max(
        0px,
        calc(100svh - 27rem - env(safe-area-inset-top) - env(safe-area-inset-bottom))
      );
    }
    .intent {
      width: min(100%, 26rem);
      margin-top: 0;
    }
    .choices {
      min-height: 13rem;
    }
    .welcome {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
      padding-bottom: 1rem;
    }
  }
</style>
