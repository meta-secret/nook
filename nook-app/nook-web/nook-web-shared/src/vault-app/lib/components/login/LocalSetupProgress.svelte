<script lang="ts">
  import { Check, LoaderCircle } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    current,
    choosingStorage = false,
    completedThrough = 0,
    pending = false,
    pendingLabel = '',
  }: {
    vault: VaultState
    current: 1 | 2 | 3
    choosingStorage?: boolean
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
  } = $props()
  const labels = $derived([
    vault.t(I18N_KEYS.FirstRunGuideProtectDevice),
    ...(choosingStorage
      ? [vault.t(I18N_KEYS.FirstRunGuideChooseStorage)]
      : [
          vault.t(I18N_KEYS.FirstRunVaultCreate),
          vault.t(I18N_KEYS.FirstRunGuideReadyDevice),
        ]),
  ])
</script>

<ol
  class="local-progress"
  class:choosing={choosingStorage}
  role="list"
  data-testid="local-setup-progress"
  aria-label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
>
  {#each labels as label, index (index)}
    {@const number = index + 1}
    {@const active = number === current}
    {@const complete =
      number <= completedThrough || number < current || current === 3}
    <li aria-current={active ? 'step' : 'false'} class:complete>
      <span class="segment" aria-hidden="true">
        <span class="number">{number}</span>
        <span class="line"></span>
        {#if complete}
          <Check size={13} strokeWidth={2.5} />
        {:else if active && pending}
          <LoaderCircle size={13} class="motion-safe:animate-spin" />
        {/if}
      </span>
      <span class="caption"
        >{active && pending && pendingLabel ? pendingLabel : label}</span
      >
      {#if complete}<span class="sr-only"
          >({vault.t(I18N_KEYS.FirstRunGuideComplete)})</span
        >{/if}
    </li>
  {/each}
</ol>

<style>
  .local-progress {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: clamp(0.5rem, 2vw, 1rem);
    list-style: none;
  }
  .choosing {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  li {
    min-width: 0;
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .segment {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    margin-bottom: 0.25rem;
  }
  .number {
    display: grid;
    place-items: center;
    width: 1.2rem;
    height: 1.2rem;
    border: 1px solid var(--setup-rule);
    border-radius: 50%;
    font: 0.6875rem/1 var(--font-mono);
  }
  .line {
    flex: 1;
    border-top: 1px dashed var(--setup-rule);
  }
  .complete .line,
  li[aria-current='step'] .line {
    border-top: 2px solid currentColor;
  }
  .complete {
    color: var(--setup-ink);
  }
  li[aria-current='step'] {
    color: var(--setup-ink);
    font-weight: 650;
  }
  li[aria-current='step'] .number {
    color: var(--setup-canvas);
    border-color: var(--setup-emphasis, var(--setup-ink));
    background: var(--setup-emphasis, var(--setup-ink));
  }
</style>
