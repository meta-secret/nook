<!-- Labelled bottom tabs. The current tab carries a titanium edge on top and
brighter type; the rest stay quiet. -->
<script lang="ts">
  import type { Shell } from './shell.svelte'
  import type { Tab } from './tab'

  let { shell, tabs }: { shell: Shell; tabs: readonly Tab[] } = $props()
</script>

<nav
  class="grid shrink-0 bg-[#0f1113] pb-[env(safe-area-inset-bottom)]"
  style="grid-template-columns: repeat({tabs.length}, minmax(0, 1fr))"
  aria-label="Sections"
>
  {#each tabs as tab (tab.screen)}
    {@const current = shell.root === tab.screen}
    <button
      type="button"
      class="relative flex h-16 flex-col items-center justify-center gap-1 text-[12px] font-medium transition before:absolute before:inset-x-3 before:top-0 before:h-[2px] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[#8fa3c0] {current
        ? 'text-[#e9e8e4] before:bg-[#8fa3c0]'
        : 'text-[#80858c] before:bg-transparent hover:text-[#c9ccd0]'}"
      aria-current={current ? 'page' : 'false'}
      data-testid="tab-{tab.screen}"
      onclick={() => shell.tab(tab.screen)}
    >
      <span class="relative">
        <tab.icon class="size-5" aria-hidden="true" />
        {#if tab.attention(shell)}
          <span
            class="absolute -top-0.5 -right-1.5 size-2 bg-[#d2b07a]"
            aria-hidden="true"
          ></span>
        {/if}
      </span>
      {tab.label}
    </button>
  {/each}
</nav>
