<script lang="ts">
  import { SetupDiagramTarget } from './setup-detail'
  import { Button } from '$lib/components/ui/button'
  import { untrack, type Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import LoginVaultNameForm from './LoginVaultNameForm.svelte'
  import { VaultNameHint } from './login-vault-name-form'
  import { ActiveVaultKind } from '$lib/vault/state/provider.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
  import {
    FirstRunExtensionStage,
    FirstRunStage,
  } from '$lib/vault/state/ui.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import LocalSetupProgress from './LocalSetupProgress.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import { focusAfterRender } from './focus-after-render'
  import { LocalSetupStep, localSetupPosition } from './local-setup-step'

  let {
    vault,
    step,
    focusOnReturn,
    pendingLabel = '',
    children,
  }: {
    vault: VaultState
    step: LocalSetupStep
    focusOnReturn: string
    pendingLabel?: string
    children: Snippet
  } = $props()

  // A review changes only which completed local step is displayed.
  let review = $state<1 | 2 | false>(false)
  let nameDraft = $state('')
  const storeId = untrack(() =>
    vault.activeVault.kind === ActiveVaultKind.Open
      ? vault.activeVault.storeId
      : '',
  )
  const epoch = untrack(() => vault.sessionEpoch)
  const saved = $derived(
    vault.localVaults.find((entry) => entry.storeId === storeId),
  )
  const sameStore = $derived(
    Boolean(storeId) &&
      vault.isAuthenticated &&
      vault.sessionEpoch === epoch &&
      vault.activeVault.kind === ActiveVaultKind.Open &&
      vault.activeVault.storeId === storeId,
  )
  const position = $derived(localSetupPosition(step))
  const ready = $derived(step === LocalSetupStep.Ready)
  const choosingSync = $derived(
    !review && (step === LocalSetupStep.Storage || step === LocalSetupStep.StorageAfterExtension),
  )
  const visible = $derived(review || position.current)
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )

  function back(): void {
    if (busy) return
    if (visible === 1) {
      const destination = new WorkspaceLocation(WorkspaceRoute.Keyrings)
      const navigation = destination.navigate()
      if (navigation.isErr()) {
        vault.errorMsg = vault.t(I18N_KEYS.ExtensionActionOpenFailed)
        return
      }
      vault.firstRun = FirstRunStage.Off
      const request: Parameters<
        VaultWorkspaceActions['applyWorkspaceRoute']
      >[0] = { route: destination.route }
      new VaultWorkspaceActions(vault).applyWorkspaceRoute(request)
      return
    }
    // Storage chosen after the extension step goes back to that step.
    if (!review && step === LocalSetupStep.StorageAfterExtension) {
      vault.firstRunExtension = FirstRunExtensionStage.Offered
      return
    }
    if (visible === 3) nameDraft = saved?.label || ''
    review = visible === 3 ? 2 : 1
    void focusAfterRender('setup-local-review-title')
  }

  async function confirmName(label: string): Promise<void> {
    if (busy || !sameStore || !saved) return
    if (label !== saved.label.trim()) {
      const request: Parameters<typeof vault.renameLocalVault>[0] = {
        storeId,
        label,
      }
      await vault.renameLocalVault(request)
      if (vault.errorMsg || !sameStore) return
    }
    next()
  }

  function next(): void {
    if (busy) return
    review = review === 1 && ready ? 2 : false
    void focusAfterRender(review ? 'setup-local-review-title' : focusOnReturn)
  }
</script>

{#snippet backControl()}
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

<DeviceSetupGuide
  {vault}
  step={1}
  {choosingSync}
  localReady={ready}
  target={choosingSync ? SetupDiagramTarget.Cloud : SetupDiagramTarget.Device}
>
  <LocalSetupProgress
    {vault}
    navigation={backControl}
    track={position.track}
    current={visible}
    completedThrough={ready ? 3 : position.current - 1}
    pending={!review && !ready && vault.isVerifying}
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
              : I18N_KEYS.FirstRunGuideNameVault,
          )}
        </h2>
      </div>
      <div class="setup-dock-controls">
        {#if review === 2}
          <LoginVaultNameForm
            {vault}
            onboarding
            initialName={nameDraft}
            onNameChange={(value: string) => {
              nameDraft = value
            }}
            onCreate={confirmName}
            isVerifying={vault.isVerifying}
            isInitializing={vault.isInitializing}
            disabled={!sameStore || !saved || vault.isSaving}
            busyLabel={vault.t(I18N_KEYS.AddSecretWorking)}
            hint={VaultNameHint.Hidden}
            testId="setup-local-continue"
            submitLabel={vault.t(I18N_KEYS.FirstRunIdentityContinue)}
          />
        {:else}
          <Button
            variant="setup"
            data-testid="setup-local-continue"
            disabled={busy}
            onclick={next}
          >
            {vault.t(I18N_KEYS.FirstRunIdentityContinue)}
          </Button>
        {/if}
      </div>
    </section>
  {:else}
    {@render children()}
  {/if}
</DeviceSetupGuide>
