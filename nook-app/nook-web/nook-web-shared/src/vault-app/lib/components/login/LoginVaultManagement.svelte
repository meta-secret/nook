<script lang="ts">
  import { ChevronRight } from '@lucide/svelte'
  import type { Snippet } from 'svelte'

  let {
    collapsible,
    label,
    children,
  }: {
    collapsible: boolean
    label: string
    children: Snippet
  } = $props()

  const panelId = $props.id()
  let expanded = $state(false)
</script>

{#if collapsible}
  <div class="mx-auto w-full max-w-[44rem]">
    <button
      type="button"
      class="inline-flex items-center gap-1 py-2 text-sm text-muted-foreground"
      data-testid="setup-manage-vaults"
      aria-expanded={expanded}
      aria-controls={panelId}
      onclick={() => (expanded = !expanded)}
    >
      <ChevronRight
        class="size-4 {expanded ? 'rotate-90' : ''}"
        aria-hidden="true"
      />
      {label}
    </button>
  </div>
{/if}
<div
  id={panelId}
  hidden={collapsible && !expanded}
  class={collapsible ? 'mx-auto w-full max-w-[44rem]' : ''}
  onfocusin={() => (expanded = true)}
>
  {@render children()}
</div>
