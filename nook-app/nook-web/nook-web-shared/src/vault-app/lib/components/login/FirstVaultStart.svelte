<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { SetupDiagramTarget } from './setup-detail'
  import { Button } from '$lib/components/ui/button'
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { onDestroy, type Snippet } from 'svelte'
  import type { NookPendingFirstDevice } from '$app-wasm'
  import { DeviceProtectionActions, DeviceProtectionActionOutcome } from '$lib/vault/device-protection.svelte'
  import FirstRunStorageStep from './FirstRunStorageStep.svelte'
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
    WorkspaceHistoryMethod,
    WorkspaceLocation,
    WorkspacePath,
    WorkspaceRoute,
    WorkspaceRouteLookupKind,
  } from '$lib/app/workspace-route'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'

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
  const publicJoin = $derived(
    WorkspaceLocation.joinRequested && !returning && !vault.isAuthenticated &&
      !vault.enrollmentFromUrlPending && !vault.localVaultPresent && !vault.localVaults.length &&
      deviceKeySetupNeeded(vault.deviceProtectionStatus),
  )
  $effect(() => {
    if (publicJoin && onUseEnrollmentCode) void focusAfterRender('join-route-heading')
  })

  // The gate owns the inline alert while these controls are mounted.
  function showProtection(): () => void {
    onLockScreen?.(true)
    return () => onLockScreen?.(false)
  }

  let choosingDevicePassphrase = $state(false)
  const nested = $derived(returning || choosingDevicePassphrase)
  let protecting = $state(false)
  const intentLocked = $derived(isBusy || isVerifying || protecting || choosingDevicePassphrase)

  async function showInvite(): Promise<void> {
    joining = true
    await focusAfterRender('join-route-heading')
  }

  async function returnFromInvite(): Promise<void> {
    if (publicJoin) {
      const result = new WorkspaceLocation(WorkspaceRoute.Vault).navigate(WorkspaceHistoryMethod.Replace)
      if (result.isErr()) {
        vault.errorMsg = vault.t(result.error.translationKey)
        return
      }
      await focusAfterRender('welcome-returning')
      return
    }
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
  }

  // Stay on welcome until a user-initiated ceremony succeeds. A dismissed
  // picker leaves no queued creation for a later unlock to complete.
  let protectionEpoch: number
  // A saved passkey can protect a new device. Keep its unpublished handle
  // here until a storage action takes ownership, or navigation releases it.
  let pending: NookPendingFirstDevice | false = false
  let choosingStorage = $state(false)
  let mounted = true
  let abandoned = false
  function current(): boolean {
    return mounted && !abandoned && protectionEpoch === vault.sessionEpoch &&
      !vault.enrollmentFromUrlPending && vault.firstRun === FirstRunStage.Off
  }

  function discard(): void {
    const handle = pending
    pending = false
    choosingStorage = false
    if (handle) handle.free()
  }

  function leavePage(): void {
    abandoned = true
    discard()
  }

  onDestroy(() => {
    mounted = false
    leavePage()
  })
  $effect(() => {
    if (choosingStorage && (!current() || (pending && !deviceKeySetupNeeded(vault.deviceProtectionStatus)))) discard()
  })

  function backFromStorage(): void {
    discard()
    void focusAfterRender('device-protection-setup-btn')
  }

  function prepareExisting(): Promise<DeviceProtectionActionOutcome> {
    abandoned = false
    const request: Parameters<DeviceProtectionActions['prepareFirstDevice']>[0] = {
      isCurrent: current,
      onPrepared: (handle) => {
        if (!current()) return handle.free()
        pending = handle
        choosingStorage = true
      },
    }
    return new DeviceProtectionActions(vault).prepareFirstDevice(request)
  }

  async function commitProtection(): Promise<boolean> {
    if (!pending || !current()) return false
    const handle = pending
    pending = false
    const request: Parameters<DeviceProtectionActions['commitFirstDevice']>[0] = {
      pending: handle,
      isCurrent: current,
    }
    const outcome = await new DeviceProtectionActions(vault).commitFirstDevice(request)
    if (outcome !== DeviceProtectionActionOutcome.Ready || !current()) {
      if (mounted) backFromStorage()
      return false
    }
    await finishProtection()
    return protectionEpoch === vault.sessionEpoch && vault.firstRun === FirstRunStage.Storage
  }

  async function finishProtection(): Promise<void> {
    if (
      pending ||
      vault.sessionEpoch !== protectionEpoch ||
      !vault.deviceProtectionReady ||
      vault.enrollmentFromUrlPending ||
      vault.firstRun !== FirstRunStage.Off
    ) return
    enterSetup()
    vault.firstRun = FirstRunStage.Protect
    await onCreate(vault.t(I18N_KEYS.FirstRunNamePlaceholder))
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

<svelte:window onpagehide={leavePage} />

{#snippet openExistingVault(savedPasskey?: Snippet)}
  <WelcomeActionPanel
    {vault}
    id="welcome-existing-routes"
    launcher="welcome-returning"
    label={vault.t(I18N_KEYS.FirstRunOpenVault)}
    title={vault.t(I18N_KEYS.FirstRunOpenYourVault)}
    target={SetupDiagramTarget.Others}
    bind:open={returning}
    disabled={intentLocked}
  >
    {#snippet icon()}<Vault size={18} aria-hidden="true" />{/snippet}
    {@render savedPasskey?.()}
    <ReturningVaultRoutes
      {vault}
      isBusy={intentLocked}
      {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
      onRecover={onConnectStorage}
    />
  </WelcomeActionPanel>
{/snippet}

{#if choosingStorage}
  <FirstRunStorageStep {vault} {commitProtection} onBack={backFromStorage} />
{:else if (publicJoin || joining) && onUseEnrollmentCode}
  <JoinThisDevice
    {publicJoin}
    {vault}
    {isVerifying}
    {onUseEnrollmentCode}
    onBack={returnFromInvite}
  />
{:else}
  <section class="welcome device-setup-layout" class:nested data-testid="first-vault-start" {@attach header?.attach}>
    <!-- A nested step draws the same diagram in its own setup shell. -->
    {#if !nested}
      <DeviceSetupArchitecture
        welcome
        {vault}
        target={SetupDiagramTarget.Device}
        {...utilities && !header?.compact ? { utilities } : {}}
      />
    {/if}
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
            {prepareExisting}
            {returning}
            bind:choosingDevicePassphrase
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
    width: 100%;
    margin-top: 1.75rem;
  }
  .intent.nested {
    margin-top: 0;
  }
  @media (width < 40rem) {
    .welcome {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
      width: min(100%, 26rem);
      padding-bottom: 0.5rem;
    }
    .intent:not(.nested) {
      margin-top: auto;
      padding-top: 1.5rem;
    }
  }
</style>
