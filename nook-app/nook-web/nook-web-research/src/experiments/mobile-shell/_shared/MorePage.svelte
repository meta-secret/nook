<!-- More: settings grouped by what they belong to. It is a list, so no lead
competes; deleting this browser's data sits last as a quieter destructive
box that opens its own confirmation. -->
<script lang="ts">
  import {
    ChevronRight,
    FileDown,
    KeyRound,
    PencilLine,
    ScrollText,
    Timer,
    Trash2,
  } from '@lucide/svelte'
  import { cn } from '$lib/utils'
  import Heading from './Heading.svelte'
  import { Recovery, Screen, Sheet } from './model'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  const saved = $derived(shell.recovery === Recovery.Saved)
</script>

<div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-8">
  <Heading eyebrow="More" title="Settings" />

  <p class={mobile.section}>Keyring · {shell.keyring.name}</p>
  <div class="flex flex-col gap-px">
    <button
      type="button"
      class={mobile.row}
      data-testid="more-recovery"
      onclick={() => shell.open(Screen.Recovery)}
    >
      <ScrollText class="size-[18px] text-[#80858c]" aria-hidden="true" />
      <span class="flex-1 text-[15px]">Recovery phrase</span>
      <span
        class="font-mono text-[11px] {saved
          ? 'text-[#9cc3a4]'
          : 'text-[#d2b07a]'}">{saved ? 'Saved' : 'Not saved'}</span
      >
      <ChevronRight class="size-4 text-[#5d6268]" aria-hidden="true" />
    </button>
    <button type="button" class={mobile.row} data-testid="more-rename">
      <PencilLine class="size-[18px] text-[#80858c]" aria-hidden="true" />
      <span class="flex-1 text-[15px]">Rename keyring</span>
      <ChevronRight class="size-4 text-[#5d6268]" aria-hidden="true" />
    </button>
  </div>

  <p class={mobile.section}>This browser</p>
  <div class="flex flex-col gap-px">
    <button type="button" class={mobile.row} data-testid="more-passphrase">
      <KeyRound class="size-[18px] text-[#80858c]" aria-hidden="true" />
      <span class="flex-1 text-[15px]">Change Passphrase</span>
      <ChevronRight class="size-4 text-[#5d6268]" aria-hidden="true" />
    </button>
    <button type="button" class={mobile.row} data-testid="more-autolock">
      <Timer class="size-[18px] text-[#80858c]" aria-hidden="true" />
      <span class="flex-1 text-[15px]">Lock after</span>
      <span class="font-mono text-[11px] text-[#a4a8ae]">5 min</span>
      <ChevronRight class="size-4 text-[#5d6268]" aria-hidden="true" />
    </button>
    <button type="button" class={mobile.row} data-testid="more-export">
      <FileDown class="size-[18px] text-[#80858c]" aria-hidden="true" />
      <span class="flex-1 text-[15px]">Save a backup file</span>
      <ChevronRight class="size-4 text-[#5d6268]" aria-hidden="true" />
    </button>
  </div>

  <button
    type="button"
    class={cn(
      mobile.alt,
      'mt-8 w-full text-[#e3a49c] shadow-[inset_0_0_0_1px_#4a2a27] hover:text-[#f0b8b0]',
    )}
    data-testid="more-delete-data"
    onclick={() => shell.show(Sheet.Delete)}
  >
    <Trash2 class="size-3.5" aria-hidden="true" /> Delete data from this browser
  </button>
</div>
