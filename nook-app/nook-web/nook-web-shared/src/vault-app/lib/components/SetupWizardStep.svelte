<!--
One step of a provider setup wizard: a square panel with a mono step index.
The open step is the panel the user acts in, so it carries the heavy left
edge (nk-panel); closed and unavailable steps stay flat.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { Snippet } from 'svelte'
  import { ChevronDown } from '@lucide/svelte'

  let {
    plain = false,
    stepNumber,
    title,
    subtitle,
    disabled = false,
    open = $bindable(false),
    testId,
    children,
  }: {
    plain?: boolean
    stepNumber: number
    title: string
    subtitle: string
    disabled?: boolean
    open?: boolean
    testId?: string
    children?: Snippet
  } = $props()

  const stepIndex = $derived(String(stepNumber).padStart(2, '0'))
</script>

{#if plain}
  {#if !disabled}<div class="grid min-w-0 gap-3" data-testid={testId}>
      {@render children?.()}
    </div>{/if}
{:else}
  <section
    class="provider-setup-section overflow-hidden transition-colors {disabled
      ? 'border border-border/40 bg-muted/10'
      : open
        ? 'nk-panel'
        : 'border border-border/60 bg-muted/15'}"
    data-testid={testId}
  >
    <Button
      variant="plain"
      class="flex w-full items-center gap-3 px-4 py-3 text-left transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none {disabled
        ? 'cursor-default'
        : open
          ? ''
          : 'hover:bg-muted/25'}"
      {disabled}
      aria-expanded={open && !disabled}
      onclick={() => {
        if (!disabled) {
          open = !open
        }
      }}
    >
      <span
        class="nk-step-index w-6 shrink-0 {open && !disabled
          ? 'text-foreground'
          : ''}"
      >
        {stepIndex}
      </span>
      <span class="min-w-0 flex-1">
        <span
          class="block text-sm font-semibold {disabled
            ? 'text-muted-foreground'
            : 'text-foreground'}"
        >
          {title}
        </span>
        <span class="block truncate text-xs text-muted-foreground"
          >{subtitle}</span
        >
      </span>
      {#if !disabled}
        <ChevronDown
          class="size-5 shrink-0 text-muted-foreground transition-transform duration-200 {open
            ? 'rotate-180'
            : ''}"
        />
      {/if}
    </Button>

    {#if open && !disabled}
      <div
        class="provider-setup-fields space-y-4 border-t border-border/60 px-4 py-4"
      >
        {@render children?.()}
      </div>
    {/if}
  </section>
{/if}

<style>
  :global(.device-setup-layout) .provider-setup-section,
  :global(.login-provider-access) .provider-setup-section {
    border: 0;
    border-radius: var(--button-radius-compact);
    background: var(--card);
  }
  :global(.device-setup-layout) .provider-setup-fields,
  :global(.login-provider-access) .provider-setup-fields {
    min-width: 0;
    border: 0;
    padding-top: 0.5rem;
  }
  :global(.device-setup-layout) .provider-setup-section .truncate,
  :global(.login-provider-access) .provider-setup-section .truncate {
    overflow-wrap: anywhere;
    white-space: normal;
    font-size: 0.875rem;
  }
</style>
