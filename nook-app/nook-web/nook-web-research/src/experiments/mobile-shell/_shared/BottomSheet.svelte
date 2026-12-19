<!-- A bottom sheet over the phone: a scrim that closes it, a grab bar, an
eyebrow and title, and the sheet's own content. Escape closes it too. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { fade, fly } from 'svelte/transition'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let {
    shell,
    eyebrow,
    title,
    testid,
    children,
  }: {
    shell: Shell
    eyebrow: string
    title: string
    testid: string
    children: Snippet
  } = $props()

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') shell.close()
  }
</script>

<svelte:window {onkeydown} />

<div class="absolute inset-0 z-40 flex flex-col justify-end">
  <button
    type="button"
    class="absolute inset-0 bg-black/60"
    aria-label="Close"
    data-testid="sheet-scrim"
    onclick={() => shell.close()}
    transition:fade={{ duration: 150 }}
  ></button>
  <div
    class="relative bg-[#15181a] px-5 pt-3 pb-[max(1.25rem,env(safe-area-inset-bottom))] shadow-[0_-1px_0_#23272b]"
    role="dialog"
    aria-modal="true"
    aria-label={title}
    data-testid={testid}
    transition:fly={{ y: 40, duration: 200 }}
  >
    <span class="mx-auto mb-4 block h-1 w-10 bg-[#2c3035]" aria-hidden="true"
    ></span>
    <p class={mobile.eyebrow}>{eyebrow}</p>
    <h2 class="mt-1.5 mb-5 text-[20px] leading-tight font-semibold">{title}</h2>
    {@render children()}
  </div>
</div>
