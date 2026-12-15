<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { InviteRowState } from './invite-row-state'
  import { Check } from '@lucide/svelte'

  let {
    step,
    label,
    testId,
    state = InviteRowState.Pending,
    handoff = false,
    numbered = true,
    focusOnEntry = false,
    children,
  }: {
    step: number
    label: string
    testId: string
    state?: InviteRowState | { complete: string }
    handoff?: boolean
    numbered?: boolean
    focusOnEntry?: boolean
    children?: Snippet
  } = $props()

  const headingId = $props.id()
  let heading: HTMLHeadingElement
  onMount(() => {
    const options: FocusOptions = { preventScroll: true }
    if (focusOnEntry) heading.focus(options)
  })
</script>

<li
  class="invite-row"
  class:handoff
  class:standalone={!numbered}
  data-testid={testId}
  data-state={typeof state === 'string' ? state : 'complete'}
  aria-labelledby={headingId}
  aria-current={state === InviteRowState.Active ? 'step' : 'false'}
>
  {#if numbered}
    <span class="marker" aria-hidden="true">
      {#if typeof state !== 'string'}<Check
          size={14}
          strokeWidth={2.25}
        />{:else}{step}{/if}
    </span>
  {/if}
  <h3
    bind:this={heading}
    id={headingId}
    tabindex="-1"
    {...focusOnEntry ? { 'data-testid': 'onboard-receipt-heading' } : {}}
  >
    {label}{#if typeof state !== 'string'}<span class="sr-only">
        ({state.complete})</span
      >{/if}
  </h3>
  {#if children}<div class="row-content">{@render children()}</div>{/if}
</li>

<style>
  .invite-row {
    --marker-size: 1.375rem;
    --invite-inset: calc(var(--marker-size) + 0.75rem);
    --rule: var(--setup-rule, var(--border));
    --ink: var(--setup-ink, var(--foreground));
    --quiet: var(--setup-quiet, var(--muted-foreground));
    position: relative;
    scroll-margin-block-start: 12px;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    overflow-wrap: anywhere;
    padding-inline-start: var(--invite-inset);
  }
  .standalone {
    padding-inline-start: 0;
  }
  .standalone > h3 {
    font-size: 0.875rem;
    font-weight: 500;
    color: var(--quiet);
  }
  .standalone > h3:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .invite-row:not(:last-child) {
    padding-block-end: 1.25rem;
  }
  .invite-row:not(:last-child, .handoff, .standalone)::before {
    content: '';
    position: absolute;
    inset-inline-start: calc(var(--marker-size) / 2 - 0.5px);
    inset-block: calc(var(--marker-size) + 0.25rem) 0.25rem;
    border-inline-start: 1px dashed var(--rule);
  }
  .invite-row[data-state='complete']::before {
    border-inline-start: 1px solid var(--quiet);
  }
  .marker {
    position: absolute;
    inset-inline-start: 0;
    inset-block-start: 0;
    display: grid;
    place-items: center;
    width: var(--marker-size);
    height: var(--marker-size);
    border: 1px solid var(--rule);
    border-radius: 50%;
    font: 0.75rem var(--font-mono, monospace);
    color: var(--quiet);
  }
  [data-state='active'] .marker {
    color: var(--setup-canvas, var(--background));
    border-color: var(--ink);
    background: var(--ink);
    box-shadow: 0 0 0 4px
      color-mix(in oklab, var(--setup-emphasis, #fc6701) 28%, transparent);
  }
  [data-state='complete'] .marker {
    color: var(--ink);
    border-color: var(--quiet);
  }
  h3 {
    min-height: var(--marker-size);
    line-height: var(--marker-size);
    font-size: 0.9375rem;
    font-weight: 600;
    color: var(--ink);
  }
  h3:focus {
    outline: none;
  }
  .invite-row:has(> h3:focus-visible) .marker {
    outline: 1px solid var(--quiet);
    outline-offset: 2px;
  }
  [data-state='pending'] h3 {
    color: var(--quiet);
    font-weight: 400;
  }
  .row-content {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
    min-width: 0;
    margin-block-start: 0.625rem;
  }
  [data-state='complete'] .row-content {
    margin-block-start: 0.25rem;
  }
</style>
