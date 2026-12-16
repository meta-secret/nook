<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { Snippet } from 'svelte'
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
    onCreate,
    onConnectStorage,
    onUseEnrollmentCode,
  }: {
    utilities?: Snippet
    vault: VaultState
    isBusy: boolean
    isVerifying: boolean
    returning?: boolean
    onCreate: (label: string) => void | Promise<void>
    onConnectStorage: () => void
    /** Present when this app can join a keyring with an enrollment code. */
    onUseEnrollmentCode?: (code: EnrollmentCodeUnlock) => void | Promise<void>
  } = $props()

  /** Joining a keyring this person already has replaces the screen. */
  let joining = $state(false)

  async function showReturning(): Promise<void> {
    returning = true
    await focusAfterRender('returning-user-heading')
  }

  async function returnToWelcome(): Promise<void> {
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

  /** The passkey comes next; the keyring's name is asked only when setup
   * creates a new one. */
  async function create(): Promise<void> {
    if (isBusy) return
    const entry = new WorkspacePath(window.location.pathname).route
    if (
      entry.kind === WorkspaceRouteLookupKind.Workspace &&
      (entry.route === WorkspaceRoute.Vault ||
        entry.route === WorkspaceRoute.Keyrings)
    ) {
      vault.openSection(WorkspaceSection.Setup)
    }
    vault.firstRunExtension = FirstRunExtensionStage.Offered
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
  <section class="welcome device-setup-layout" data-testid="first-vault-start">
    <DeviceSetupArchitecture welcome {vault} {...utilities ? { utilities } : {}} />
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
        onclick={() => void create()}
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
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-bottom: 2rem;
  }
</style>
