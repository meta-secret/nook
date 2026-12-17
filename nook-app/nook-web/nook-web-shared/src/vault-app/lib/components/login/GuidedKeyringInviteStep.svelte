<script lang="ts">
  import { SetupDiagramTarget } from './setup-detail'
  import { Button } from '$lib/components/ui/button'
  import { LoaderCircle } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { localizeProviderLabel } from '$lib/auth/providers'
  import {
    GuidedKeyringInviteActions,
    GuidedKeyringInvitePhase,
  } from '$lib/vault/guided-keyring-invite'
  import { KeyringStandingPresentation } from '../keyring-control/keyring-standing'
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
  const snapshot = $derived(vault.keyringControl.snapshot)
  const activeMember = $derived(
    snapshot &&
      snapshot.keyringId === step.keyringId &&
      new KeyringStandingPresentation(snapshot).isMember()
      ? snapshot
      : false,
  )
  const mount = $derived(
    vault.keyringControl.mounts.find((row) => row.id === step.mountId),
  )
  const selectedCloud = $derived.by(() => {
    if (!mount) return ''
    const request: Parameters<typeof localizeProviderLabel>[0] = {
      label: mount.label,
      t: vault.t,
    }
    return localizeProviderLabel(request)
  })

  const target = $derived.by(() => {
    switch (step.phase) {
      case GuidedKeyringInvitePhase.Unlock:
      case GuidedKeyringInvitePhase.VerifyingPasskey:
        return SetupDiagramTarget.Device
      case GuidedKeyringInvitePhase.Connecting:
      case GuidedKeyringInvitePhase.Opening:
        return SetupDiagramTarget.Cloud
      case GuidedKeyringInvitePhase.Preparing:
      case GuidedKeyringInvitePhase.Ready:
      case GuidedKeyringInvitePhase.Failed:
        return SetupDiagramTarget.Others
    }
  })
  const progress = $derived.by(() => {
    switch (step.phase) {
      case GuidedKeyringInvitePhase.Opening:
        return vault.t(I18N_KEYS.CloudInventoryOpeningKeyring)
      case GuidedKeyringInvitePhase.VerifyingPasskey:
        return vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
      case GuidedKeyringInvitePhase.Connecting:
        return vault.t(I18N_KEYS.CloudInventoryConnectingKeyring)
      case GuidedKeyringInvitePhase.Preparing:
        return vault.t(I18N_KEYS.CloudInventoryPreparingInvite)
      case GuidedKeyringInvitePhase.Unlock:
      case GuidedKeyringInvitePhase.Failed:
      case GuidedKeyringInvitePhase.Ready:
        return ''
    }
  })

  function manageAccounts(): void {
    actions.leave()
    vault.openSection(WorkspaceSection.Sync)
  }
</script>

{#if step.phase === GuidedKeyringInvitePhase.Ready && vault.deviceProtectionReady && activeMember && mount}
  {#key step.keyringId + ':' + step.mountId}
    <AddDeviceFlow
      {vault}
      skipLabel={vault.t(I18N_KEYS.AddDeviceSkipToDashboard)}
      keyringName={activeMember.keyringLabel || step.label}
      keyringId={step.keyringId}
      preferredMountId={mount.id}
      {selectedCloud}
      deviceCount={activeMember.deviceCount}
      onBack={() => actions.leave()}
      onCloudStep={() => actions.backToCloud()}
      onOpenSync={manageAccounts}
      onManageAccounts={manageAccounts}
    />
  {/key}
{:else}
  <DeviceSetupGuide {vault} {target} step={2}>
    {#snippet navigation()}
      <SetupDockBack
        label={vault.t(I18N_KEYS.WorkspaceBackToIdentities)}
        disabled={Boolean(progress) || vault.isVerifying}
        onBack={() => actions.leave()}
        testId="guided-keyring-invite-back"
      />
    {/snippet}
    <div class="setup-dock-row" data-testid="guided-keyring-invite-preparation">
      {#if step.phase === GuidedKeyringInvitePhase.Unlock}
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
      {:else if step.phase === GuidedKeyringInvitePhase.Failed}
        <p role="alert">{step.failure}</p>
        <div class="setup-dock-controls">
          <Button
            variant="setup"
            data-testid="guided-keyring-invite-retry"
            onclick={() => void actions.retry()}
            >{vault.t(I18N_KEYS.DevicesAccessTryAgain)}</Button
          >
        </div>
      {:else if progress}
        <p role="status" class="flex items-center gap-2">
          <LoaderCircle
            size={16}
            class="shrink-0 motion-safe:animate-spin"
            aria-hidden="true"
          />
          {progress}
        </p>
      {:else}
        <p role="alert">{vault.t(I18N_KEYS.CloudInventoryReselectKeyring)}</p>
      {/if}
    </div>
  </DeviceSetupGuide>
{/if}
