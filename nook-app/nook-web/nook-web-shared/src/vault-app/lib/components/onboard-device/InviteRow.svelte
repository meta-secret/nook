<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { Check } from '@lucide/svelte'

  let {
    label,
    testId,
    active = false,
    complete = '',
    focusOnEntry = false,
    children,
  }: {
    label: string
    testId: string
    active?: boolean
    complete?: string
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

<section
  class="invite-row"
  data-testid={testId}
  data-state={active ? 'active' : complete ? 'complete' : 'pending'}
  aria-labelledby={headingId}
  aria-current={active ? 'step' : 'false'}
>
  <h3
    bind:this={heading}
    id={headingId}
    tabindex="-1"
    {...focusOnEntry ? { 'data-testid': 'onboard-receipt-heading' } : {}}
  >
    {#if complete}<Check size={15} aria-hidden="true" />{/if}
    {label}{#if complete}<span class="sr-only"> ({complete})</span>{/if}
  </h3>
  {#if children}<div class="row-content">{@render children()}</div>{/if}
</section>

<style>
  .invite-row {
    min-width: 0;
    padding-block: 0.75rem;
    border-top: 1px solid var(--setup-rule, var(--border));
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.9375rem;
    font-weight: 600;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  [data-state='pending'] h3 {
    color: var(--setup-quiet, var(--muted-foreground));
    font-weight: 400;
  }
  .row-content {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
    margin-top: 0.5rem;
  }
  .invite-row[data-state='complete']:has(.row-content) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 0.75rem;
  }
  .invite-row[data-state='complete']:has(
      :global(.phrase-review [aria-expanded='true'])
    ) {
    grid-template-columns: minmax(0, 1fr);
    gap: 0;
  }
  @media (max-width: 30rem) {
    .invite-row[data-state='complete']:has(:global(.phrase-review)) {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }
  }
  [data-state='complete'] .row-content {
    margin-top: 0;
  }
</style>
