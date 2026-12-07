<!-- Setup stages describe what happens between the illustrated devices or services. -->
<script lang="ts">
  import VaultPictogram from "./VaultPictogram.svelte"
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
    class="relative mt-[1.375rem] flex min-w-6 flex-1 -translate-y-1/2 items-center justify-center text-muted-foreground"
  >
    <span
      class="absolute inset-x-0 bottom-full mb-1 text-center text-[10px] leading-tight"
    >
      {arrow.label}
    </span>
    {#if arrow.kind === FirstRunDiagramArrowKind.Back}
      <ChevronLeft class="size-3.5" aria-hidden="true" />
    {:else}
      <ChevronRight class="size-3.5" aria-hidden="true" />
    {/if}
  </span>
{/snippet}

{#snippet node(box: FirstRunDiagramNode)}
  <div class="flex min-w-0 flex-col items-center gap-2">
    <span
      class="grid h-11 w-12 shrink-0 place-items-center {box.artwork
        ? ''
        : box.current
          ? 'rounded-lg bg-foreground text-background'
          : 'text-muted-foreground'}"
      data-testid={box.testId}
      {...box.current ? { 'aria-current': 'step' } : {}}
    >
      {#if box.artwork}
        <VaultPictogram kind={box.artwork} />
      {:else}
        <span class="flex items-center gap-1" aria-hidden="true">
          {#each box.icons as Icon, index (index)}
            <Icon class={box.icons.length > 1 ? 'size-4' : 'size-5'} />
          {/each}
        </span>
      {/if}
    </span>
    <span class="max-w-24 text-center text-xs leading-tight {box.current
      ? 'font-semibold text-foreground'
      : 'text-muted-foreground'}">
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
