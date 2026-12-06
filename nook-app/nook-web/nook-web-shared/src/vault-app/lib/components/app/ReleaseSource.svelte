<script lang="ts">
  import { ChevronDown, GitCommitHorizontal } from '@lucide/svelte'
  let { commit, label }: { commit: string; label: string } = $props()
</script>

<details class="group min-w-0 max-w-full text-xs text-muted-foreground">
  <summary
    class="inline-flex min-h-11 cursor-pointer list-none flex-wrap items-center gap-x-1.5 rounded-sm hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
  >
    <GitCommitHorizontal class="size-3.5 shrink-0" aria-hidden="true" />
    {label} <code>{commit.slice(0, 12)}</code>
    <ChevronDown
      class="size-3 shrink-0 group-open:rotate-180"
      aria-hidden="true"
    />
  </summary>
  <code class="mb-2 block select-all break-all text-foreground">{commit}</code>
</details>
