<!-- Switch keyring: each keyring is a row; tapping one opens it. Making or
joining another keyring are smaller boxed alternatives under the list. -->
<script lang="ts">
  import { Check, Plus, UserPlus } from '@lucide/svelte'
  import Avatar from '../../keyring-onboarding/setup/Avatar.svelte'
  import { cn } from '$lib/utils'
  import BottomSheet from './BottomSheet.svelte'
  import { secretCount, vaultCount } from './plural'
  import { keyrings } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

<BottomSheet
  {shell}
  eyebrow="Keyrings"
  title="Switch keyring"
  testid="keyring-sheet"
>
  <ul class="flex flex-col gap-px">
    {#each keyrings as keyring (keyring.id)}
      {@const current = keyring.id === shell.keyringId}
      <li>
        <button
          type="button"
          class={cn(mobile.row, current ? 'bg-[#1d2124]' : '')}
          aria-current={current ? 'true' : 'false'}
          data-testid="keyring-option-{keyring.id}"
          onclick={() => shell.switchKeyring(keyring.id)}
        >
          <Avatar words={keyring.words} name={keyring.name} size={36} />
          <span class="min-w-0 flex-1">
            <span class="block truncate text-[15px] font-semibold"
              >{keyring.name}</span
            >
            <span class="block truncate text-[13px] text-[#80858c]"
              >{vaultCount(shell.vaultsFor(keyring.id))} · {secretCount(
                shell.countFor(keyring.id),
              )}</span
            >
          </span>
          {#if current}
            <Check class="size-4 shrink-0 text-[#8fa3c0]" aria-label="Open" />
          {/if}
        </button>
      </li>
    {/each}
  </ul>
  <div class="mt-4 grid grid-cols-2 gap-2">
    <button type="button" class={mobile.alt} data-testid="keyring-new">
      <Plus class="size-3.5" aria-hidden="true" /> New keyring
    </button>
    <button type="button" class={mobile.alt} data-testid="keyring-join">
      <UserPlus class="size-3.5" aria-hidden="true" /> Join keyring
    </button>
  </div>
</BottomSheet>
