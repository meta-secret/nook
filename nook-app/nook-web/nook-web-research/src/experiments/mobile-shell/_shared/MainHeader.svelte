<!-- A root screen's header: the keyring switcher leads on the left and opens
the keyrings sheet; the variant supplies its icon buttons on the right. -->
<script lang="ts">
  import { ChevronDown } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import Avatar from '../../keyring-onboarding/setup/Avatar.svelte'
  import { Sheet } from './model'
  import type { Shell } from './shell.svelte'

  let { shell, actions }: { shell: Shell; actions: Snippet } = $props()
</script>

<header
  class="flex h-16 shrink-0 items-center gap-1 pr-2 pl-3 pt-[env(safe-area-inset-top)]"
>
  <button
    type="button"
    class="flex h-11 min-w-0 items-center gap-2.5 pr-2 pl-1 transition hover:bg-[#181b1e] focus-visible:outline-2 focus-visible:outline-[#8fa3c0]"
    aria-label="Keyring {shell.keyring.name}, switch keyring"
    data-testid="header-keyring"
    onclick={() => shell.show(Sheet.Keyrings)}
  >
    <Avatar words={shell.keyring.words} name={shell.keyring.name} size={30} />
    <span class="truncate text-[17px] font-semibold">{shell.keyring.name}</span>
    <ChevronDown class="size-4 shrink-0 text-[#80858c]" aria-hidden="true" />
  </button>
  <span class="flex-1"></span>
  <div class="flex items-center">
    {@render actions()}
  </div>
</header>
