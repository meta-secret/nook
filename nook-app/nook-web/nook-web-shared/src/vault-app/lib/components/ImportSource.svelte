<script lang="ts">
  import type { Snippet } from 'svelte'
  import { ChevronDown } from '@lucide/svelte'

  let { title, open, onToggle, testId, children }: {
    title: string
    open: boolean
    onToggle: () => void
    testId: string
    children: Snippet
  } = $props()
</script>

<section class="min-w-0 max-w-full rounded-sm border border-border bg-background {open ? 'w-full' : ''}" data-testid={testId}>
  <button
    type="button"
    class="flex min-h-11 w-full items-center gap-2 px-3 py-2 text-start hover:bg-muted focus-visible:outline-2 focus-visible:-outline-offset-2"
    aria-expanded={open}
    onclick={onToggle}
  >
    <span class="grow text-sm font-medium">{title}</span>
    <ChevronDown class="size-3.5 shrink-0 text-muted-foreground {open ? 'rotate-180' : ''}" aria-hidden="true" />
  </button>
  {#if open}
    <div class="grid gap-4 border-t border-border p-4">
      {@render children()}
    </div>
  {/if}
</section>
