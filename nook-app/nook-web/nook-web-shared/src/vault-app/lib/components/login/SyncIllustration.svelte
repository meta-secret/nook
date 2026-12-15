<script lang="ts">
  import { Check, CloudOff, LockKeyhole } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import { SetupCloudBrand } from './setup-cloud-service'
  import { SyncExample } from './setup-detail'

  let {
    vault,
    example,
    onExample,
  }: {
    vault: VaultState
    example: SyncExample | false
    onExample: (choice: SyncExample) => void
  } = $props()

  const group = $props.id()
  const options = [
    { value: SyncExample.Drive, label: I18N_KEYS.ProviderPickerGoogleDrive },
    { value: SyncExample.S3, label: I18N_KEYS.FirstRunGuideS3Brand },
    { value: SyncExample.Offline, label: I18N_KEYS.FirstRunGuideDetailOffline },
  ]
</script>

<div
  class="segments"
  role="radiogroup"
  aria-label={vault.t(I18N_KEYS.FirstRunGuideDetailCloud)}
>
  {#each options as choice (choice.value)}
    <label>
      <input
        type="radio"
        name={group}
        value={choice.value}
        checked={example === choice.value}
        onchange={() => onExample(choice.value)}
      />
      {#if choice.value === SyncExample.Drive}
        <SetupCloudMark brand={SetupCloudBrand.Drive} />
      {:else if choice.value === SyncExample.S3}
        <SetupCloudMark brand={SetupCloudBrand.S3} />
      {:else}
        <CloudOff aria-hidden="true" />
      {/if}
      {vault.t(choice.label)}
      {#if example === choice.value}
        <span class="check"
          ><Check size={14} strokeWidth={2.5} aria-hidden="true" /></span
        >
      {/if}
    </label>
  {/each}
</div>
<p role="status">
  {#if example === SyncExample.Offline}
    <CloudOff size={16} aria-hidden="true" />
    {vault.t(I18N_KEYS.FirstRunGuideDetailLocal)}
  {:else}
    <LockKeyhole size={16} aria-hidden="true" />
    {vault.t(I18N_KEYS.FirstRunGuideDetailSync)}
  {/if}
</p>

<style>
  .segments {
    display: grid;
    grid-template-columns: 1.5fr 1fr 1.1fr;
    padding: 3px;
    background: color-mix(in srgb, var(--setup-ink) 6%, transparent);
    border-radius: 0.375rem;
    gap: 3px;
  }
  label {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.375rem;
    min-width: 0;
    min-height: 44px;
    padding: 8px 18px;
    border-radius: 0.25rem;
    cursor: pointer;
    overflow-wrap: anywhere;
    text-align: center;
    line-height: 1.25;
    color: var(--setup-quiet);
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: pointer;
  }
  label > :global(svg) {
    flex: none;
    width: 22px;
    height: 22px;
  }
  label:hover,
  label:has(:checked) {
    color: var(--setup-ink);
  }
  label:has(:checked) {
    background: var(--setup-canvas);
    box-shadow: inset 0 0 0 1px var(--setup-rule);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  .check {
    position: absolute;
    right: 5px;
    top: 5px;
    pointer-events: none;
  }
  p {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.75rem;
    text-align: center;
    text-wrap: balance;
  }
  p :global(svg) {
    flex: none;
  }
  @media (max-width: 30rem) {
    label {
      flex-direction: column;
      padding-inline: 4px;
    }
    .check {
      right: 3px;
      top: 3px;
    }
  }
</style>
