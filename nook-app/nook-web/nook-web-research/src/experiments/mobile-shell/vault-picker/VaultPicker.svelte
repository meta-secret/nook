<!-- Shell C's home: the keyring's vaults as full-width boxes. Tapping one
opens it as its own page. -->
<script lang="ts">
  import { ChevronRight, Vault } from '@lucide/svelte'
  import { cn } from '$lib/utils'
  import Heading from '../_shared/Heading.svelte'
  import { secretCount } from '../_shared/plural'
  import { mobile } from '../_shared/mobile-ui'
  import type { Shell } from '../_shared/shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

<div class="min-h-0 flex-1 overflow-y-auto px-5 pt-4 pb-6">
  <Heading eyebrow="Vaults" title="Open a vault" />
  <ul class="flex flex-col gap-px" aria-label="Vaults">
    {#each shell.vaults as vault (vault.id)}
      <li>
        <button
          type="button"
          class={cn(mobile.row, 'min-h-[72px]')}
          data-testid="vault-open-{vault.id}"
          onclick={() => shell.openVault(vault.id)}
        >
          <span class={cn(mobile.tile, 'size-11')}
            ><Vault class="size-5" aria-hidden="true" /></span
          >
          <span class="min-w-0 flex-1">
            <span class="block truncate text-[17px] font-semibold"
              >{vault.name}</span
            >
            <span class="mt-0.5 block font-mono text-[12px] text-[#80858c]"
              >{secretCount(shell.countIn(vault.id))}</span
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
</div>
