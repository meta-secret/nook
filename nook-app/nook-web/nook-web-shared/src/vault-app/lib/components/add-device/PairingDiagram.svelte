<!-- Device invitation progress through the selected sync provider. -->
<script lang="ts">
  import { ArrowRight } from '@lucide/svelte'
  import { PictogramKind } from '../login/pictogram-kind'
  import VaultPictogram from '../login/VaultPictogram.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { PairingStage } from './pairing-stage'

  let {
    vault,
    stage,
    providerLabel,
  }: {
    vault: VaultState
    stage: PairingStage
    /** The mount the invite goes through; empty before one exists. */
    providerLabel: string
  } = $props()

  const cloudMissing = $derived(stage === PairingStage.Cloud)
  const issued = $derived(stage === PairingStage.Issued)
  const firstLink = $derived(cloudMissing ? 'off' : 'on')
  const secondLink = $derived(issued ? 'on' : 'off')
</script>

{#snippet label(text: string, strong: boolean)}
  <!-- One line: a long provider name truncates, whole on hover. -->
  <span
    class="w-16 truncate text-center sm:w-20 text-[11px] leading-tight {strong
      ? 'font-semibold text-foreground'
      : 'text-muted-foreground'}"
    title={text}
  >
    {text}
  </span>
{/snippet}

<div
  class="flex items-start gap-1 sm:gap-2"
  data-testid="pairing-diagram"
  data-stage={stage}
>
  <div class="flex flex-col items-center gap-2">
    <span class="nk-pair-node" data-state="on">
      <VaultPictogram kind={PictogramKind.Device} />
    </span>
    {@render label(vault.t(I18N_KEYS.JoinThisDevice), true)}
  </div>
  <span class="nk-pair-link" data-state={firstLink} aria-hidden="true"
    ><ArrowRight size={14} /></span
  >
  <div class="flex flex-col items-center gap-2">
    <span class="nk-pair-node" data-state={cloudMissing ? 'missing' : 'on'}>
      <VaultPictogram kind={PictogramKind.Cloud} />
    </span>
    {@render label(providerLabel || vault.t(I18N_KEYS.JoinNodeProvider), false)}
  </div>
  <span class="nk-pair-link" data-state={secondLink} aria-hidden="true"
    ><ArrowRight size={14} /></span
  >
  <div class="flex flex-col items-center gap-2">
    <span class="nk-pair-node" data-state={issued ? 'on' : 'off'}>
      <VaultPictogram kind={PictogramKind.ApprovedDevices} />
    </span>
    {@render label(vault.t(I18N_KEYS.JoinNodeJoiner), issued)}
  </div>
</div>
