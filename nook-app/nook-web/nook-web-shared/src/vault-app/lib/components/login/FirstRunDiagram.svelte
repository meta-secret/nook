<!--
A setup step drawn small: a row of boxes joined by arrows, the one the step
is about filled in. A word on each arrow says what one box does to the next.
A box standing for a kind of service shows the marks of those services.
The steps say what they are for with it instead of a paragraph.
-->
<script lang="ts">
  import { ChevronLeft, ChevronRight } from '@lucide/svelte'
  import {
    FirstRunDiagramArrowKind,
    type FirstRunDiagramArrow,
    type FirstRunDiagramNode,
    type FirstRunDiagramView,
  } from './first-run-diagram'

  type LabelledArrow = Exclude<
    FirstRunDiagramArrow,
    { readonly kind: FirstRunDiagramArrowKind.Start }
  >

  let { diagram }: { diagram: FirstRunDiagramView } = $props()
</script>

{#snippet link(arrow: LabelledArrow)}
  <span
    class="relative mt-[1.375rem] flex min-w-6 flex-1 -translate-y-1/2 items-center text-muted-foreground"
  >
    <span
      class="absolute inset-x-0 bottom-full mb-1 text-center text-[10px] leading-tight"
    >
      {arrow.label}
    </span>
    {#if arrow.kind === FirstRunDiagramArrowKind.Back}
      <ChevronLeft class="-mr-1 size-3.5" aria-hidden="true" />
      <span
        class="h-px flex-1 border-t border-dashed border-border"
        aria-hidden="true"
      ></span>
    {:else}
      <span
        class="h-px flex-1 border-t border-dashed border-border"
        aria-hidden="true"
      ></span>
      <ChevronRight class="-ml-1 size-3.5" aria-hidden="true" />
    {/if}
  </span>
{/snippet}

{#snippet node(box: FirstRunDiagramNode)}
  <div class="flex w-11 flex-col items-center gap-2">
    <span
      class="grid size-11 shrink-0 place-items-center rounded-[var(--button-radius-compact)] {box.current
        ? 'bg-foreground text-background'
        : 'bg-card text-muted-foreground'}"
      data-testid={box.testId}
      {...box.current ? { 'aria-current': 'step' } : {}}
    >
      <span class="flex items-center gap-1 grayscale" aria-hidden="true">
        {#each box.icons as Icon, index (index)}
          <Icon class={box.icons.length > 1 ? 'size-4' : 'size-5'} />
        {/each}
      </span>
    </span>
    <span
      class="w-24 shrink-0 text-center text-[11px] leading-tight {box.current
        ? 'font-semibold text-foreground'
        : 'text-muted-foreground'}"
    >
      {box.label}
    </span>
  </div>
{/snippet}

<figure
  class="m-0 mx-auto flex w-full max-w-md items-start gap-x-2 px-8"
  aria-label={diagram.label}
  data-testid={diagram.testId}
>
  {#each diagram.nodes as box (box.testId)}
    {#if box.arrow.kind !== FirstRunDiagramArrowKind.Start}
      {@render link(box.arrow)}
    {/if}
    {@render node(box)}
  {/each}
</figure>
