<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { Snippet } from 'svelte'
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
    if (
      vault.deviceProtectionReady &&
      new GuidedSetupCatalog(vault).provisional
    ) {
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
    <DeviceSetupArchitecture
      welcome
      {vault}
      {...utilities ? { utilities } : {}}
    />
    <div class="paths" data-testid="setup-actions">
      <Button
        variant="plain"
        id="first-run-create-keyring-btn"
        data-testid="first-run-create-keyring-btn"
        aria-labelledby="create-vault-label"
        aria-describedby="create-vault-hint"
        disabled={isBusy}
        onclick={() => void create()}
      >
        <strong id="create-vault-label"
          >{vault.t(I18N_KEYS.FirstRunCreate)}</strong
        >
        <span id="create-vault-hint"
          >{vault.t(I18N_KEYS.FirstRunFirstDevicePath)}</span
        >
        <ArrowRight size={18} aria-hidden="true" />
      </Button>
      <Button
        variant="plain"
        id="welcome-returning"
        data-testid="welcome-returning"
        aria-labelledby="open-vault-label"
        aria-describedby="open-vault-hint"
        disabled={isBusy}
        onclick={showReturning}
      >
        <strong id="open-vault-label"
          >{vault.t(I18N_KEYS.FirstRunAlreadyUseNook)}</strong
        >
        <span id="open-vault-hint"
          >{vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}</span
        >
        <ArrowRight size={18} aria-hidden="true" />
      </Button>
    </div>
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-block: clamp(0.5rem, 3vh, 2rem) 1.5rem;
  }
  .paths {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    grid-auto-rows: 1fr;
    gap: 0.75rem;
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
  }
  .paths :global(button) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-content: center;
    align-items: center;
    gap: 0.25rem 0.5rem;
    min-height: 44px;
    padding: 1rem;
    border: 1px solid color-mix(in srgb, var(--setup-ink) 42%, transparent);
    background: var(--setup-canvas);
    color: var(--setup-ink);
    text-align: start;
    line-height: 1.35;
  }
  .paths :global(button:first-child) {
    border-color: var(--setup-signal);
    background: var(--setup-signal);
    color: var(--primary-foreground);
  }
  :global(.paths button:first-child) span {
    color: inherit;
  }
  .paths strong {
    font-size: 1rem;
    font-weight: 600;
  }
  .paths span {
    grid-column: 1;
    color: var(--setup-quiet);
    font-size: 0.875rem;
    text-wrap: pretty;
  }
  .paths :global(svg) {
    grid-area: 1 / 2 / span 2;
  }
  .paths :global(button:hover) {
    border-color: var(--setup-ink);
    box-shadow: 0 0 0 1px var(--setup-ink);
  }
  .paths :global(button:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .paths :global(button:disabled) {
    opacity: 0.55;
  }
  @media (max-width: 540px) {
    .welcome {
      padding-block: 0 1rem;
    }
    .paths :global(button) {
      padding: 0.75rem 1rem;
    }
    .paths {
      grid-auto-rows: auto;
      grid-template-columns: 1fr;
      gap: 0.5rem;
    }
  }
</style>
