<!-- The phone: full-bleed on a narrow screen, a 390 × 844 device on a wide
one. Sheets position against it. The catalog link shows only on wide screens
so it never covers the shell's own header. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import ExperimentBack from '$lib/components/ExperimentBack.svelte'

  let {
    navigate,
    title,
    testid,
    children,
  }: {
    navigate: (path: string) => void
    title: string
    testid: string
    children: Snippet
  } = $props()
</script>

<svelte:head>
  <title>{title} · Nook research</title>
</svelte:head>

<main class="min-h-svh bg-[#0b0c0d] text-[#e9e8e4] md:py-10">
  <div class="hidden md:block">
    <ExperimentBack {navigate} />
  </div>
  <div
    class="relative mx-auto flex h-svh w-full flex-col overflow-hidden bg-[#111315] md:h-[844px] md:w-[390px] md:shadow-[0_0_0_1px_#23272b]"
    data-testid={testid}
  >
    {@render children()}
  </div>
</main>
