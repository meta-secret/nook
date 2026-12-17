<!-- Sub-step progress for one setup stage, with the stage's back control. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Check, LoaderCircle } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    label,
    labels,
    current,
    testId,
    compactCurrent = false,
    completedThrough = 0,
    pending = false,
    pendingLabel = '',
    navigation,
  }: {
    vault: VaultState
    /** Accessible name of the stage these sub-steps belong to. */
    label: string
    labels: readonly string[]
    current: number
    testId: string
    compactCurrent?: boolean
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
  } = $props()
</script>

{#snippet progress()}<ol
  class="local-progress"
  class:compact-current={compactCurrent}
  style:--steps={labels.length}
  role="list"
  data-testid={testId}
  aria-label={label}
>
  {#each labels as caption, index (index)}
    {@const number = index + 1}
    {@const active = number === current}
    {@const complete = number <= completedThrough || number < current}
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
        ><span class="caption-text">{active && pending && pendingLabel ? pendingLabel : caption}</span>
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
      aria-label={label}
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
  /* Leave room for the longest receiver caption before sharing a row with Back. */
  :global(.receiving) .local-progress-row {
    flex-wrap: wrap;
  }
  :global(.receiving) .local-progress-row .local-progress {
    flex-basis: calc(var(--steps) * 5.5rem);
  }
  .local-progress {
    container: sub-progress / inline-size;
  }
  .local-progress {
    display: grid;
    width: 100%;
    grid-template-columns: repeat(var(--steps), minmax(0, 1fr));
    gap: 6px;
    list-style: none;
  }
  li {
    min-width: 0;
    display: grid;
    gap: 0.5rem;
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    line-height: 1.35;
    /* Break a word only when it cannot fit its column at all: `anywhere`
       shrinks the min-content width and splits labels like "Passphrase". */
    overflow-wrap: break-word;
  }
  /* One continuous track in the architecture's ruler language: unfilled
     ground is ticks, done segments are solid, the current one is filled in
     the signal colour up to a glowing edge. */
  .track {
    --signal: var(--setup-emphasis, #fc6701);
    position: relative;
    display: block;
    height: 9px;
    background: repeating-linear-gradient(
        90deg,
        var(--setup-rule) 0 1px,
        transparent 1px 6px
      )
      center / 100% 9px no-repeat;
  }
  .fill {
    position: absolute;
    left: 0;
    top: 3px;
    height: 3px;
    width: 0;
    background: var(--setup-ink);
    transition: width 320ms ease-out;
  }
  .complete .fill {
    width: 100%;
    background: var(--setup-quiet);
  }
  li[aria-current='step'] .fill {
    width: 50%;
    background: var(--signal);
  }
  li[aria-current='step'] .fill::after {
    content: '';
    position: absolute;
    right: -1px;
    top: -3px;
    width: 2px;
    height: 9px;
    background: var(--signal);
    box-shadow: 0 0 8px 1px var(--signal);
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
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.15rem 0.4rem;
  }
  /* A label may shrink below its longest word only when nothing else fits. */
  .caption-text {
    min-width: 0;
    hyphens: auto;
  }
  /* Finished steps keep naming what was done, a size below the current one. */
  .complete .caption-text {
    font-size: 0.75rem;
  }
  /* Too narrow for every label: steps still ahead keep only their numbers;
     finished steps and the current one keep their names and wrap. */
  @container sub-progress (width < 30rem) {
    :global(.receiving) .caption-text {
      flex-basis: 100%;
      overflow-wrap: anywhere;
    }
    li:not([aria-current='step']):not(.complete) .caption-text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  @container sub-progress (width < 22rem) {
    :global(.receiving) .caption-text {
      font-size: 0.75rem;
      letter-spacing: -0.025em;
    }
  }
  .caption :global(.caption-icon) {
    align-self: center;
    flex: none;
  }
  .step-number {
    flex: none;
    white-space: nowrap;
    font: 0.6875rem/1 var(--font-mono);
    letter-spacing: 0.04em;
    opacity: 0.7;
  }
  .complete {
    color: var(--setup-quiet);
  }
  li[aria-current='step'] {
    color: var(--setup-ink);
    font-weight: 650;
  }
  @media (width < 40rem) {
    :global(.receiving) .local-progress-row .local-progress {
      flex-basis: 13rem;
    }
    .local-progress-row {
      flex-wrap: wrap;
      gap: 0.5rem;
    }
    .step-navigation {
      max-width: 100%;
    }
    .step-navigation :global(.setup-dock-back) {
      border: none;
      padding-inline: 0.25rem;
    }
    .local-progress {
      display: flex;
      gap: 0.5rem;
    }
    li {
      flex: 1 0 2rem;
      gap: 0.375rem;
      align-content: start;
    }
    li[aria-current='step'] {
      flex: 4 1 8rem;
    }
    li:not([aria-current='step']) .caption-text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
    .compact-current li:not([aria-current='step']),
    .compact-current .track,
    .compact-current .step-number,
    .complete .step-number {
      display: none;
    }
    .track {
      --signal: var(--success);
      height: 3px;
      background: var(--setup-rule);
    }
    .fill {
      top: 0;
    }
    li[aria-current='step'] .fill::after {
      content: none;
    }
    .caption {
      align-items: center;
    }
    li[aria-current='step'] .caption-text {
      overflow-wrap: anywhere;
      font-size: 0.875rem;
    }
  }
</style>
