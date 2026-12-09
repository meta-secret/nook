<script lang="ts">
  import type { Snippet } from 'svelte'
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
    navigation,
  }: {
    vault: VaultState
    current: 1 | 2 | 3
    choosingStorage?: boolean
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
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

{#snippet progress()}<ol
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
    <li
      aria-current={active ? 'step' : 'false'}
      class:complete
      class:pending={active && pending}
    >
      <span class="track" aria-hidden="true"><span class="fill"></span></span>
      <span class="caption">
        {#if complete}<Check
            class="caption-icon"
            size={13}
            strokeWidth={2.5}
            aria-hidden="true"
          />{:else if active && pending}<LoaderCircle
            class="caption-icon motion-safe:animate-spin"
            size={13}
            aria-hidden="true"
          />{/if}<span class="step-number" aria-hidden="true">0{number}</span
        >{active && pending && pendingLabel ? pendingLabel : label}
      </span>
      {#if complete}<span class="sr-only"
          >({vault.t(I18N_KEYS.FirstRunGuideComplete)})</span
        >{/if}
    </li>
  {/each}
</ol>{/snippet}

{#if navigation}
  <div class="local-progress-row">
    <nav
      class="step-navigation"
      aria-label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
      data-testid="setup-navigation"
    >
      {@render navigation()}
    </nav>
    {@render progress()}
  </div>
{:else}
  {@render progress()}
{/if}

<style>
  .local-progress-row {
    display: flex;
    align-items: center;
    gap: clamp(0.75rem, 2.5vw, 1.25rem);
    width: 100%;
  }
  .step-navigation {
    flex: none;
  }
  .step-navigation :global(.setup-dock-back) {
    border: 1px dashed var(--setup-dim);
    padding-inline: 0.875rem;
  }
  .step-navigation :global(.setup-dock-back:enabled:hover) {
    background: var(--setup-action);
    border-color: var(--setup-ink);
  }
  .step-navigation :global(.setup-dock-back:disabled) {
    opacity: 0.55;
  }
  .local-progress-row .local-progress {
    flex: 1;
    min-width: 0;
  }
  .local-progress {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 4px;
    list-style: none;
  }
  .choosing {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  li {
    min-width: 0;
    display: grid;
    gap: 0.5rem;
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  /* One continuous track: done segments are full, the current one is half
     filled in the signal colour, later ones are empty. */
  .track {
    position: relative;
    display: block;
    height: 4px;
    overflow: hidden;
    background: var(--setup-rule);
  }
  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    width: 0;
    background: var(--setup-ink);
    transition: width 320ms ease-out;
  }
  .complete .fill {
    width: 100%;
  }
  li[aria-current='step'] .fill {
    width: 50%;
    background: var(--setup-emphasis, var(--setup-ink));
  }
  @media (prefers-reduced-motion: no-preference) {
    .pending .fill {
      animation: progress-pulse 1.2s ease-in-out infinite alternate;
    }
  }
  @keyframes progress-pulse {
    from {
      width: 35%;
    }
    to {
      width: 80%;
    }
  }
  .caption {
    display: flex;
    align-items: baseline;
    gap: 0.4rem;
  }
  .caption :global(.caption-icon) {
    align-self: center;
    flex: none;
  }
  .step-number {
    font: 0.6875rem/1 var(--font-mono);
    letter-spacing: 0.04em;
    opacity: 0.7;
  }
  .complete {
    color: var(--setup-ink);
  }
  li[aria-current='step'] {
    color: var(--setup-ink);
    font-weight: 650;
  }
</style>
