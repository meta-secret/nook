<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { focusAfterRender } from './focus-after-render'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { RefreshCw } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import ReturningVaultRoutes from './ReturningVaultRoutes.svelte'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from './DeviceSetupVaultCopy.svelte'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import type { EnrollmentCodeUnlock } from './login-create-vault-chooser-contract'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    WorkspacePath,
    WorkspaceRoute,
    WorkspaceRouteLookupKind,
  } from '$lib/app/workspace-route'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'

  let {
    vault,
    isBusy,
    isVerifying,
    returning = $bindable(false),
    onCreate,
    onConnectStorage,
    onUseEnrollmentCode,
  }: {
    vault: VaultState
    isBusy: boolean
    isVerifying: boolean
    returning?: boolean
    onCreate: (label: string) => void | Promise<void>
    onConnectStorage: () => void
    /** Present when this app can join an identity with an enrollment code. */
    onUseEnrollmentCode?: (code: EnrollmentCodeUnlock) => void | Promise<void>
  } = $props()

  /** Joining an identity this person already has replaces the screen. */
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

  /** The passkey comes next; the identity's name is asked only when setup
   * creates a new one. */
  async function create(): Promise<void> {
    if (isBusy) return
    const entry = new WorkspacePath(window.location.pathname).route
    if (
      entry.kind === WorkspaceRouteLookupKind.Workspace &&
      (entry.route === WorkspaceRoute.Vault ||
        entry.route === WorkspaceRoute.Identities)
    ) {
      vault.openSection(WorkspaceSection.Setup)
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
  <section class="welcome" data-testid="first-vault-start">
    <DeviceSetupGuide {vault} step={1}>
      <DeviceSetupVaultCopy
        {vault}
        caption={vault.t(I18N_KEYS.FirstRunGuideCreateOffline)}
      />
      <Button
        type="button"
        disabled={isBusy}
        class="device-setup-primary"
        id="first-run-create-identity-btn"
        data-testid="first-run-create-identity-btn"
        onclick={() => void create()}
      >
        {#if isBusy}<RefreshCw
            class="size-4 animate-spin"
            aria-hidden="true"
          />{/if}
        {vault.t(I18N_KEYS.FirstRunCreate)}
      </Button>
    </DeviceSetupGuide>

    <button
      type="button"
      id="welcome-returning"
      class="welcome-returning"
      data-testid="welcome-returning"
      disabled={isBusy}
      onclick={showReturning}
    >
      {vault.t(I18N_KEYS.FirstRunAlreadyUseNook)}
    </button>
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-block: clamp(0.75rem, 2vw, 1.25rem) 2rem;
  }
  .welcome-returning {
    display: block;
    min-height: 2.75rem;
    margin: 0.75rem auto 0;
    padding-inline: 0.75rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
    text-decoration: underline;
    text-underline-offset: 0.22em;
  }
  .welcome-returning:hover,
  .welcome-returning:focus-visible {
    color: var(--foreground);
  }
</style>
