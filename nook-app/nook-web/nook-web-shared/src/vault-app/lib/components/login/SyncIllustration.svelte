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
    justify-content: flex-end;
    margin-top: clamp(1rem, 2vw, 1.5rem);
  }
  .preview :global([role='radiogroup']) {
    max-width: 100%;
    border-color: color-mix(in srgb, var(--foreground) 16%, transparent);
  }
  .preview :global(button) {
    min-height: 34px;
    min-width: 0;
    padding: 0.375rem 0.75rem;
    font-size: 0.875rem;
    color: var(--muted-foreground);
    cursor: pointer;
    line-height: 1.25;
  }
  .preview :global(button[aria-checked='true']) {
    color: var(--foreground);
    background-color: color-mix(in srgb, var(--foreground) 12%, transparent);
  }
  .preview :global(button[aria-checked='false']:hover) {
    color: var(--foreground);
    background-color: color-mix(in srgb, var(--foreground) 6%, transparent);
  }
  .preview :global(button:focus-visible) {
    outline: 2px solid var(--foreground);
    outline-offset: 2px;
    z-index: 1;
  }
  @media (pointer: coarse) {
    .preview :global(button) {
      min-height: 44px;
    }
  }
</style>
