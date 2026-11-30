<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { focusAfterRender } from './focus-after-render'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { ArrowRight, RefreshCw } from '@lucide/svelte'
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
      <div class="setup-dock-row">
        <DeviceSetupVaultCopy {vault} />
        <div class="setup-dock-controls">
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
        </div>
      </div>
      <button
        type="button"
        id="welcome-returning"
        class="handoff"
        data-testid="welcome-returning"
        aria-labelledby="handoff-label"
        aria-describedby="handoff-prompt"
        disabled={isBusy}
        onclick={showReturning}
      >
        <strong id="handoff-label"
          >{vault.t(I18N_KEYS.FirstRunAlreadyUseNook)}</strong
        >
        <span id="handoff-prompt"
          >{vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}</span
        >
        <ArrowRight size={18} aria-hidden="true" />
      </button>
    </DeviceSetupGuide>
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-block: clamp(0.75rem, 2vw, 1.25rem) 2rem;
  }
  .handoff {
    width: 100%;
    min-height: 44px;
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.25rem 1rem;
    padding-block: 0.65rem;
    border-top: 1px solid var(--setup-rule);
    text-align: start;
    color: var(--setup-quiet);
    font-size: 0.875rem;
    line-height: 1.4;
  }
  .handoff strong {
    color: var(--setup-ink);
    font-weight: 600;
  }
  .handoff:hover {
    background: var(--setup-action);
  }
  .handoff:focus-visible {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .handoff:disabled {
    opacity: 0.55;
  }
  @media (max-width: 640px) {
    .handoff {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .handoff span {
      grid-column: 1;
    }
    .handoff :global(svg) {
      grid-area: 1 / 2 / span 2;
    }
  }
</style>
