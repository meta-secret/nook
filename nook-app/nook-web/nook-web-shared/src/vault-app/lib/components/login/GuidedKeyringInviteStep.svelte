<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { localizeProviderLabel } from '$lib/auth/providers'
  import { GuidedKeyringInviteActions } from '$lib/vault/guided-keyring-invite'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import AddDeviceFlow from '../add-device/AddDeviceFlow.svelte'
  import DeviceProtectionGate from '../DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '../device-protection-gate-state'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import SetupDockBack from './SetupDockBack.svelte'

  let {
    vault,
    step,
  }: {
    vault: VaultState
    step: Exclude<VaultState['guidedKeyringInvite'], false>
  } = $props()
  const actions = $derived(new GuidedKeyringInviteActions(vault))
  const snapshot = $derived(vault.identityControl.snapshot)
  const mount = $derived(
    vault.identityControl.mounts.find((row) => row.id === step.mountId),
  )
  const selectedCloud = $derived.by(() => {
    if (!mount) return ''
    const request: Parameters<typeof localizeProviderLabel>[0] = {
      label: mount.label,
      t: vault.t,
    }
    return localizeProviderLabel(request)
  })

  function manageAccounts(): void {
    actions.leave()
    vault.openSection(WorkspaceSection.Sync)
  }
</script>

{#if step.phase === 'ready' && vault.deviceProtectionReady && snapshot && snapshot.identityId === step.identityId && snapshot.standing === 'member' && mount}
  {#key step.identityId + ':' + step.mountId}
    <AddDeviceFlow
      {vault}
      identityName={snapshot.identityLabel || step.label}
      keyringId={step.identityId}
      preferredMountId={mount.id}
      {selectedCloud}
      deviceCount={snapshot.deviceCount}
      onBack={() => actions.leave()}
      onOpenSync={manageAccounts}
      onManageAccounts={manageAccounts}
    />
  {/key}
{:else}
  <DeviceSetupGuide {vault} step={2}>
    {#snippet navigation()}
      <SetupDockBack
        label={vault.t(I18N_KEYS.WorkspaceBackToIdentities)}
        disabled={step.phase === 'connecting' || vault.isVerifying}
        onBack={() => actions.leave()}
        testId="guided-keyring-invite-back"
      />
    {/snippet}
    <div class="setup-dock-row" data-testid="guided-keyring-invite-preparation">
      {#if step.phase === 'unlock'}
        <div class="setup-dock-context">
          <h2>{vault.t(I18N_KEYS.FirstRunUnlockDevice)}</h2>
        </div>
        <div class="setup-dock-controls">
          <DeviceProtectionGate
            {vault}
            frame={DeviceProtectionGateFrame.Onboarding}
            creationOnly={false}
            initializeSession={false}
            recoveryAppId={vault.deviceId}
            onBeforeProtectionAction={() => {}}
            onProtectionReady={() => void actions.retry()}
          />
        </div>
      {:else if step.phase === 'failed'}
        <p role="alert">{step.failure}</p>
        <div class="setup-dock-controls">
          <button
            class="device-setup-primary"
            type="button"
            data-testid="guided-keyring-invite-retry"
            onclick={() => void actions.retry()}
            >{vault.t(I18N_KEYS.DevicesAccessTryAgain)}</button
          >
        </div>
      {:else}
        <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
      {/if}
    </div>
  </DeviceSetupGuide>
{/if}
