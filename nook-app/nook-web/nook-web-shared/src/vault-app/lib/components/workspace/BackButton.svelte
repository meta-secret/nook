<!--
A square Back button beside a page title. Show the destination when
nested navigation leaves two Back controls on screen.
-->
<script lang="ts">
  import { Button } from "$lib/components/ui/button";
  import { ArrowLeft } from "@lucide/svelte";

  let {
    label,
    testId,
    disabled = false,
    showLabel = false,
    onBack,
  }: {
    /** Where Back goes, for screen readers and the tooltip. */
    label: string;
    testId: string;
    disabled?: boolean;
    showLabel?: boolean;
    onBack: () => void;
  } = $props();
</script>

<Button
  variant="plain"
  class="inline-flex {showLabel ? 'min-h-11 gap-2 px-3 text-sm' : 'size-11'} shrink-0 items-center justify-center border border-border bg-background/60 text-foreground transition-colors hover:border-foreground/60 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:pointer-events-none disabled:opacity-50"
  aria-label={label}
  {...showLabel ? {} : { title: label }}
  data-testid={testId}
  {disabled}
  onclick={onBack}
>
  <ArrowLeft class="size-5" aria-hidden="true" />
  {#if showLabel}{label}{/if}
</Button>
