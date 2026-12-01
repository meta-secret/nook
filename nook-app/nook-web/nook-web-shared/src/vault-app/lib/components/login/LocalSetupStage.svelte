<script lang="ts">
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import LocalSetupProgress from './LocalSetupProgress.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import { focusAfterRender } from './focus-after-render'

  let {
    vault,
    current,
    vaultName = '',
    focusOnReturn,
    pendingLabel = '',
    children,
  }: {
    vault: VaultState
    current: 2 | 3
    vaultName?: string
    focusOnReturn: string
    pendingLabel?: string
    children: Snippet
  } = $props()

  // A review changes only which completed local step is displayed.
  let review = $state<1 | 2 | false>(false)
  const visible = $derived(review || current)
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )

  function back(): void {
    if (busy) return
    if (visible === 1) {
      const destination = new WorkspaceLocation(WorkspaceRoute.Identities)
      const navigation = destination.navigate()
      if (navigation.isErr()) {
        vault.errorMsg = vault.t(navigation.error.translationKey)
        return
      }
      vault.firstRun = FirstRunStage.Off
      const request: Parameters<
        VaultWorkspaceActions['applyWorkspaceRoute']
      >[0] = { route: destination.route }
      new VaultWorkspaceActions(vault).applyWorkspaceRoute(request)
      return
    }
    review = visible === 3 ? 2 : 1
    void focusAfterRender('setup-local-review-title')
  }

  function next(): void {
    if (busy) return
    review = review === 1 && current === 3 ? 2 : false
    void focusAfterRender(review ? 'setup-local-review-title' : focusOnReturn)
  }
</script>

<DeviceSetupGuide {vault} step={1} localReady={current === 3}>
  {#snippet navigation()}
    <SetupDockBack
      label={vault.t(
        visible === 1
          ? I18N_KEYS.WorkspaceBackToIdentities
          : I18N_KEYS.CommonBack,
      )}
      testId="setup-local-back"
      disabled={busy}
      onBack={back}
    />
  {/snippet}
  <LocalSetupProgress
    {vault}
    current={visible}
    completedThrough={current === 3 ? 3 : 1}
    pending={!review && current === 2 && vault.isVerifying}
    {pendingLabel}
  />
  {#if review}
    <section class="setup-dock-row" aria-labelledby="setup-local-review-title">
      <div class="setup-dock-context">
        <h2
          id="setup-local-review-title"
          data-testid="setup-local-review-title"
          tabindex="-1"
        >
          {vault.t(
            review === 1
              ? I18N_KEYS.FirstRunProtectionReady
              : I18N_KEYS.FirstRunVaultReady,
          )}
        </h2>
        {#if review === 2 && vaultName}<p>{vaultName}</p>{/if}
      </div>
      <div class="setup-dock-controls">
        <button
          type="button"
          class="device-setup-primary"
          data-testid="setup-local-continue"
          disabled={busy}
          onclick={next}
        >
          {vault.t(I18N_KEYS.FirstRunIdentityContinue)}
        </button>
      </div>
    </section>
  {:else}
    {@render children()}
  {/if}
</DeviceSetupGuide>
