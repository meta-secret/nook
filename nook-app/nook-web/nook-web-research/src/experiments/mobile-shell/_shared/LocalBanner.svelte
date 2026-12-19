<!-- A slim warning while the keyring lives only in this browser. Tapping it
opens the sync journey; it disappears once a cloud holds a copy. -->
<script lang="ts">
  import { ChevronRight, HardDrive } from '@lucide/svelte'
  import { SyncStage } from './model'
  import type { Shell } from './shell.svelte'

  let { shell, onOpen }: { shell: Shell; onOpen: () => void } = $props()
</script>

{#if shell.sync === SyncStage.LocalOnly}
  <button
    type="button"
    class="relative flex min-h-11 w-full shrink-0 items-center gap-3 bg-[#17191b] py-2 pr-3 pl-4 text-left text-[13px] leading-snug text-[#d6d5d1] transition before:absolute before:inset-y-0 before:left-0 before:w-[2px] before:bg-[#d2b07a] hover:bg-[#1c1f22] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[#8fa3c0]"
    data-testid="banner-local"
    onclick={onOpen}
  >
    <HardDrive class="size-4 shrink-0 text-[#d2b07a]" aria-hidden="true" />
    <span class="min-w-0 flex-1 text-balance"
      >Only in this browser. Clearing site data erases it.</span
    >
    <ChevronRight class="size-4 shrink-0 text-[#80858c]" aria-hidden="true" />
  </button>
{/if}
