<script lang="ts">
  import type { Snippet } from 'svelte'
  let { shellWidth, children }: { shellWidth: string; children: Snippet } =
    $props()
</script>

<header class="app-header border-b border-border bg-card">
  <div
    class="app-header-inner mx-auto flex items-center justify-between gap-4 px-4 py-2 max-[400px]:gap-1.5 max-[360px]:px-2 sm:px-6 {shellWidth}"
  >
    {@render children()}
  </div>
</header>
