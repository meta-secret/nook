<!-- A sheet of plain choices, such as where to import from or what to do with
the open vault. Each row is a full-width box. -->
<script lang="ts">
  import { ChevronRight } from '@lucide/svelte'
  import BottomSheet from './BottomSheet.svelte'
  import type { MenuItem } from './menu'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let {
    shell,
    eyebrow,
    title,
    testid,
    items,
  }: {
    shell: Shell
    eyebrow: string
    title: string
    testid: string
    items: readonly MenuItem[]
  } = $props()
</script>

<BottomSheet {shell} {eyebrow} {title} {testid}>
  <ul class="flex flex-col gap-px">
    {#each items as item (item.id)}
      <li>
        <button
          type="button"
          class={mobile.row}
          data-testid="menu-{item.id}"
          onclick={() => shell.close()}
        >
          <span class={mobile.tile}
            ><item.icon class="size-[18px]" aria-hidden="true" /></span
          >
          <span class="min-w-0 flex-1">
            <span class="block truncate text-[15px] font-semibold"
              >{item.label}</span
            >
            <span class="block truncate text-[13px] text-[#80858c]"
              >{item.hint}</span
            >
          </span>
          <ChevronRight
            class="size-4 shrink-0 text-[#5d6268]"
            aria-hidden="true"
          />
        </button>
      </li>
    {/each}
  </ul>
</BottomSheet>
