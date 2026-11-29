<!-- First visit to Nook on this browser, including setup opened from the extension. -->
<script lang="ts">
  import { tick } from 'svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { BookOpen, ScanFace, RefreshCw } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import ReturningVaultRoutes from './ReturningVaultRoutes.svelte'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import DeviceSetupVaultCopy from './DeviceSetupVaultCopy.svelte'
  import JoinThisDevice from '$lib/components/join/JoinThisDevice.svelte'
  import type { EnrollmentCodeUnlock } from './login-create-vault-chooser-contract'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'

  let {
    vault,
    isBusy,
    isVerifying,
    onCreate,
    onConnectStorage,
    onUseEnrollmentCode,
  }: {
    vault: VaultState
    isBusy: boolean
    isVerifying: boolean
    onCreate: (label: string) => void | Promise<void>
    onConnectStorage: () => void
    /** Present when this app can join an identity with an enrollment code. */
    onUseEnrollmentCode?: (code: EnrollmentCodeUnlock) => void | Promise<void>
  } = $props()

  /** Joining an identity this person already has replaces the screen. */
  let joining = $state(false)

  async function showInvite(): Promise<void> {
    joining = true
    await tick()
    document.getElementById('join-route-heading')?.focus()
  }

  async function returnFromInvite(): Promise<void> {
    joining = false
    await tick()
    document.getElementById('welcome-invite-route')?.focus()
  }

  /** The passkey comes next; the identity's name is asked only when setup
   * creates a new one. */
  async function create(): Promise<void> {
    if (isBusy) return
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
  <section class="welcome" data-testid="first-vault-start">
    <DeviceSetupGuide {vault} step={1}>
      <DeviceSetupVaultCopy
        {vault}
        caption={vault.t(I18N_KEYS.FirstRunGuideCreateOffline)}
      />
      <Button
        type="button"
        disabled={isBusy}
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

    <ReturningVaultRoutes
      {vault}
      {isBusy}
      {...onUseEnrollmentCode ? { onInvite: showInvite } : {}}
      onRecover={onConnectStorage}
    />

    <div class="welcome-utilities">
      <button
        type="button"
        data-testid="first-vault-how-it-works"
        onclick={() => vault.openHelp()}
      >
        <BookOpen class="size-4" aria-hidden="true" />
        {vault.t(I18N_KEYS.FirstRunHowItWorks)}
      </button>
      <button
        type="button"
        data-testid="login-access-check-link"
        onclick={() => new VaultWorkspaceActions(vault).openAccessCheck()}
      >
        <ScanFace class="size-4" aria-hidden="true" />
        {vault.t(I18N_KEYS.FirstRunPathCheck)}
      </button>
    </div>
  </section>
{/if}

<style>
  .welcome {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-block: clamp(1rem, 5vh, 3.5rem);
  }
  .welcome-utilities {
    display: flex;
    flex-wrap: wrap;
    column-gap: 1.75rem;
    margin-top: 0.45rem;
  }
  .welcome-utilities button {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .welcome-utilities button:hover {
    color: var(--foreground);
  }
</style>
