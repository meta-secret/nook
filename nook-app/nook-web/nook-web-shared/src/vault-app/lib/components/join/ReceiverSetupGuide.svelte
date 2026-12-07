<script lang="ts">
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupWorkspace from '../login/SetupWorkspace.svelte'
  import { ReceiverStage } from './receiver-stage'

  let {
    vault,
    stage,
    fromInvite = false,
    showStageTitle = false,
    navigation,
    children,
    footer,
  }: {
    vault: VaultState
    stage: ReceiverStage
    fromInvite?: boolean
    showStageTitle?: boolean
    navigation?: Snippet
    children?: Snippet
    footer?: Snippet
  } = $props()
  const saving = $derived(
    stage === ReceiverStage.SaveOffline || stage === ReceiverStage.Saved,
  )
  const labels = $derived([
    vault.t(I18N_KEYS.ReceiverConnectDevice),
    vault.t(
      stage === ReceiverStage.Saved
        ? I18N_KEYS.ReceiverSaved
        : I18N_KEYS.ReceiverSaveOffline,
    ),
  ] as const)
</script>

<SetupWorkspace
  {...navigation ? { navigation } : {}}
  receiving
  {fromInvite}
  {vault}
  {labels}
  {...showStageTitle ? { headingTitle: labels[saving ? 1 : 0] } : {}}
  step={saving ? 5 : 4}
  complete={stage === ReceiverStage.Saved}
  {...footer ? { footer } : {}}
>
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
    font-size: 1.06rem;
    font-weight: 560;
  }
  .unavailable p {
    color: var(--setup-quiet);
    font-size: 0.85rem;
    line-height: 1.5;
  }
</style>
