<!-- The open vault's secrets: search first, the vault choice when the keyring
has more than one vault, then the list. A tapped secret opens as its own
page; nothing expands in place. -->
<script lang="ts">
  import { ChevronRight, Search } from '@lucide/svelte'
  import { cn } from '$lib/utils'
  import { kindInfo } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell, chips }: { shell: Shell; chips: boolean } = $props()
</script>

<div class="min-h-0 flex-1 overflow-y-auto px-5 pt-4 pb-6">
  <label class="relative block">
    <span class="sr-only">Search {shell.vault.name}</span>
    <Search
      class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-[#5d6268]"
      aria-hidden="true"
    />
    <input
      class={cn(mobile.input, 'mt-0 pl-9')}
      type="search"
      placeholder="Search {shell.vault.name}"
      data-testid="search"
      bind:value={shell.query}
    />
  </label>

  {#if chips && shell.vaults.length > 1}
    <div class="mt-3 flex flex-wrap gap-2" role="group" aria-label="Vault">
      {#each shell.vaults as vault (vault.id)}
        {@const picked = vault.id === shell.vaultId}
        <button
          type="button"
          class="{mobile.choice} {picked ? mobile.picked : mobile.unpicked}"
          aria-pressed={picked}
          data-testid="vault-chip-{vault.id}"
          onclick={() => shell.pickVault(vault.id)}
        >
          {vault.name}
          <span class="font-mono text-[11px] text-[#80858c]"
            >{shell.countIn(vault.id)}</span
          >
        </button>
      {/each}
    </div>
  {/if}

  <ul class="mt-4 flex flex-col gap-px" aria-label="Secrets">
    {#each shell.visible as secret (secret.id)}
      {@const info = kindInfo(secret.kind)}
      <li>
        <button
          type="button"
          class={mobile.row}
          data-testid="secret-{secret.id}"
          onclick={() => shell.openSecret(secret)}
        >
          <span class={mobile.tile}
            ><info.icon class="size-[18px]" aria-hidden="true" /></span
          >
          <span class="min-w-0 flex-1">
            <span class="block truncate text-[15px] font-semibold"
              >{secret.name}</span
            >
            <span class="mt-0.5 block truncate text-[13px] text-[#80858c]"
              >{secret.detail}</span
            >
          </span>
          <ChevronRight
            class="size-4 shrink-0 text-[#5d6268]"
            aria-hidden="true"
          />
        </button>
      </li>
    {:else}
      <li class="{mobile.plate} text-[14px] text-[#80858c]">
        {shell.query ? 'No secret matches.' : 'No secrets in this vault yet.'}
      </li>
    {/each}
  </ul>
</div>
