<script lang="ts">
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupWorkspace from '../login/SetupWorkspace.svelte'
  import { ReceiverStage } from './receiver-stage'

  let {
    vault,
    stage,
    children,
    footer,
  }: {
    vault: VaultState
    stage: ReceiverStage
    children?: Snippet
    footer?: Snippet
  } = $props()
  const needsLink = $derived(
    stage === ReceiverStage.OpenLink || stage === ReceiverStage.Unavailable,
  )
  const labels = $derived([
    vault.t(
      needsLink
        ? I18N_KEYS.ReceiverOpenLink
        : I18N_KEYS.AddDeviceReceiverOpened,
    ),
    vault.t(
      stage === ReceiverStage.Saved
        ? I18N_KEYS.ReceiverSaved
        : stage === ReceiverStage.SaveOffline
          ? I18N_KEYS.ReceiverSaveOffline
          : I18N_KEYS.ReceiverSignInCloud,
    ),
  ])
</script>

<SetupWorkspace
  receiving
  {vault}
  {labels}
  step={needsLink ? 4 : 5}
  complete={stage === ReceiverStage.Saved}
  {...footer ? { footer } : {}}
>
  {#if stage === ReceiverStage.Unavailable}
    <div class="unavailable" role="status">
      <h2>{vault.t(I18N_KEYS.ReceiverUnavailable)}</h2>
      <p>{vault.t(I18N_KEYS.ReceiverUnavailableHint)}</p>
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
