<script lang="ts">
  import {
    ChoiceChips,
    ChoiceLayout,
    type ChoiceChip,
  } from '$lib/components/ui/choice-chips'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SyncExample } from './setup-detail'

  let {
    vault,
    example,
    onExample,
  }: {
    vault: VaultState
    example: SyncExample
    onExample: (choice: SyncExample) => void
  } = $props()

  const label = $derived(vault.t(I18N_KEYS.FirstRunGuideDetailCloud))
  const options: ChoiceChip<SyncExample>[] = $derived([
    {
      value: SyncExample.Offline,
      label: vault.t(I18N_KEYS.FirstRunGuideDetailOffline),
    },
    {
      value: SyncExample.Cloud,
      label: vault.t(I18N_KEYS.FirstRunGuideMyCloud),
    },
  ])
</script>

<div class="preview">
  <span>{label}</span>
  <ChoiceChips
    layout={ChoiceLayout.Segmented}
    {label}
    choices={options}
    value={example}
    disabled={false}
    testid="sync-preview"
    onpick={onExample}
  />
  <span class="sr-only" aria-live="polite">
    {#if example === SyncExample.Offline}
      {vault.t(I18N_KEYS.FirstRunGuideDetailLocal)}
    {:else}
      {vault.t(I18N_KEYS.FirstRunGuideDetailSync)}
    {/if}
  </span>
</div>

<style>
  .preview {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.625rem;
    margin-top: clamp(1rem, 2vw, 1.5rem);
    color: var(--setup-quiet);
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.25;
    text-wrap: balance;
    overflow-wrap: anywhere;
  }
  .preview :global([role='radiogroup']) {
    align-self: center;
    max-width: 65%;
  }
  .preview :global(button) {
    min-height: 40px;
    min-width: 0;
    padding: 0.5rem clamp(0.5rem, 2vw, 0.875rem);
    cursor: pointer;
    line-height: 1.25;
  }
  .preview :global(button:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
    z-index: 1;
  }
  @media (pointer: coarse) {
    .preview :global(button) {
      min-height: 44px;
    }
  }
</style>
