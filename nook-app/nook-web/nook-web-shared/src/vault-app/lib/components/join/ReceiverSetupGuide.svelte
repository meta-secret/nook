<script lang="ts">
  import { Cloud, Link2, Shield, KeyRound, Flag } from '@lucide/svelte'
  import { SetupDiagramTarget } from '../login/setup-detail'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupWorkspace from '../login/SetupWorkspace.svelte'
  import SetupSubProgress from '../login/SetupSubProgress.svelte'
  import { ReceiverJoinStep, ReceiverStage } from './receiver-stage'

  let {
    vault,
    stage,
    fromInvite = false,
    driveInvite = false,
    joinStep = false,
    syncing = false,
    pending = false,
    navigation,
    children,
    footer,
  }: {
    vault: VaultState
    stage: ReceiverStage
    fromInvite?: boolean
    driveInvite?: boolean
    /** The join's sub-step, shown as a labelled track with the back control. */
    joinStep?: ReceiverJoinStep | false
    syncing?: boolean
    pending?: boolean
    navigation?: Snippet
    children?: Snippet
    footer?: Snippet
  } = $props()
  const saving = $derived(
    stage === ReceiverStage.SaveOffline || stage === ReceiverStage.Saved,
  )
  const target = $derived.by(() => {
    if (syncing) return SetupDiagramTarget.Cloud
    if (saving) return SetupDiagramTarget.Device
    if (stage === ReceiverStage.Unavailable) return SetupDiagramTarget.Others
    switch (joinStep) {
      case ReceiverJoinStep.Protect:
        return SetupDiagramTarget.Device
      case ReceiverJoinStep.Link:
        return driveInvite ? SetupDiagramTarget.Cloud : SetupDiagramTarget.Others
      case ReceiverJoinStep.Passphrase:
        return SetupDiagramTarget.Others
      case ReceiverJoinStep.Cloud:
      case ReceiverJoinStep.Sync:
      case false: // Guided backup recovery has no invitation sub-steps.
        return SetupDiagramTarget.Cloud
    }
  })
  const labels = $derived([
    vault.t(I18N_KEYS.ReceiverConnectDevice),
    vault.t(
      stage === ReceiverStage.Saved
        ? I18N_KEYS.ReceiverSaved
        : I18N_KEYS.ReceiverSaveOffline,
    ),
  ])
  const joinLabels = $derived([
    vault.t(driveInvite ? I18N_KEYS.ReceiverStepCloud : I18N_KEYS.ReceiverStepLink),
    vault.t(I18N_KEYS.ReceiverStepProtect),
    vault.t(I18N_KEYS.ReceiverStepPassphrase),
    ...(driveInvite ? [] : [vault.t(I18N_KEYS.ReceiverStepCloud)]),
    vault.t(I18N_KEYS.ReceiverStepSync),
  ])
</script>

<SetupWorkspace
  {target}
  {...navigation && !joinStep ? { navigation } : {}}
  receiving
  {fromInvite}
  {vault}
  {labels}
  step={saving ? 5 : 4}
  complete={stage === ReceiverStage.Saved}
  {...footer ? { footer } : {}}
>
  {#if joinStep}
    <SetupSubProgress
      icons={[driveInvite ? Cloud : Link2, Shield, KeyRound, ...(driveInvite ? [] : [Cloud]), Flag]}
      {vault}
      label={vault.t(I18N_KEYS.ReceiverProgress)}
      labels={joinLabels}
      current={joinStep}
      completedThrough={stage === ReceiverStage.Saved ? joinLabels.length : 0}
      testId="receiver-join-progress"
      {pending}
      {...navigation ? { navigation } : {}}
    />
  {/if}
  {#if stage === ReceiverStage.Unavailable}
    <div class="unavailable" role="status">
      <h2 id="join-unavailable-heading" tabindex="-1">
        {vault.t(I18N_KEYS.ReceiverUnavailable)}
      </h2>
      <p id="join-unavailable-hint">
        {vault.t(I18N_KEYS.ReceiverUnavailableHint)}
      </p>
    </div>
  {/if}
  {@render children?.()}
</SetupWorkspace>

<style>
  .unavailable {
    flex-basis: 100%;
    min-width: 0;
  }
  .unavailable h2 {
    font-size: 1.25rem;
    font-weight: 560;
  }
  .unavailable p {
    color: var(--setup-quiet);
    font-size: 1rem;
    line-height: 1.5;
  }
</style>
