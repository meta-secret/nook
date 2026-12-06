<script lang="ts">
  import type { Snippet } from 'svelte'
  import { ChevronDown } from '@lucide/svelte'
  let {
    commit,
    label,
    name,
    children,
  }: { commit: string; label: string; name: string; children: Snippet } =
    $props()
</script>

<details class="group min-w-0">
  <summary
    aria-label={name + ' · ' + label}
    class="inline-flex min-h-11 max-w-full cursor-pointer list-none flex-wrap items-center gap-x-1.5 rounded-sm hover:underline hover:underline-offset-4 focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
  >
    {@render children()}
    <ChevronDown
      class="size-3 shrink-0 text-muted-foreground group-open:rotate-180"
      aria-hidden="true"
    />
  </summary>
  <div class="pb-3 text-xs text-muted-foreground">
    {label}
    <code class="mt-1 block select-all break-all text-foreground">{commit}</code
    >
  </div>
</details>
