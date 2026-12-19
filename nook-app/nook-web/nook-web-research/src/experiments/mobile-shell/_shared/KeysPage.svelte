<!-- What opens the keyring: the keyring leads, and a quiet connector joins it
to each key that opens it. An unsaved Recovery phrase is the one lead. -->
<script lang="ts">
  import { Fingerprint, KeyRound, ScrollText } from '@lucide/svelte'
  import Avatar from '../../keyring-onboarding/setup/Avatar.svelte'
  import Heading from './Heading.svelte'
  import { Recovery, Screen } from './model'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  const saved = $derived(shell.recovery === Recovery.Saved)
  const keys = $derived([
    {
      id: 'passkey',
      icon: Fingerprint,
      name: 'Passkey',
      detail: 'Password manager',
      state: 'Ready',
      warn: false,
    },
    {
      id: 'passphrase',
      icon: KeyRound,
      name: 'Passphrase',
      detail: 'Unlocks this browser',
      state: 'Set',
      warn: false,
    },
    {
      id: 'recovery',
      icon: ScrollText,
      name: 'Recovery phrase',
      detail: '12 words, on paper',
      state: saved ? 'Saved' : 'Not saved',
      warn: !saved,
    },
  ])
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-6">
    <Heading eyebrow="Keys" title="What opens {shell.keyring.name}" />
    <div class="{mobile.plate} flex items-center gap-3">
      <Avatar words={shell.keyring.words} name={shell.keyring.name} size={40} />
      <div class="min-w-0 flex-1">
        <p class="truncate text-[16px] font-semibold">{shell.keyring.name}</p>
        <p class="mt-0.5 {mobile.mono}">{shell.keyring.words}</p>
      </div>
    </div>
    <ul class="relative ml-5 border-l border-[#2c3035]! pt-2">
      {#each keys as key (key.id)}
        <li class="relative pt-2 pl-5">
          <span
            class="absolute top-[34px] left-0 w-5 border-t border-[#2c3035]!"
            aria-hidden="true"
          ></span>
          <div class="{mobile.plate} flex items-center gap-3 py-3">
            <span class={mobile.tile}
              ><key.icon class="size-[18px]" aria-hidden="true" /></span
            >
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[15px] font-semibold"
                >{key.name}</span
              >
              <span class="block truncate text-[13px] text-[#80858c]"
                >{key.detail}</span
              >
            </span>
            <span
              class="shrink-0 font-mono text-[11px] {key.warn
                ? 'text-[#d2b07a]'
                : 'text-[#9cc3a4]'}">{key.state}</span
            >
          </div>
        </li>
      {/each}
    </ul>
  </div>
  {#if !saved}
    <div class={mobile.dock}>
      <button
        type="button"
        class={mobile.lead}
        data-testid="keys-recovery"
        onclick={() => shell.open(Screen.Recovery)}
      >
        <ScrollText class="size-5" aria-hidden="true" /> Save Recovery phrase
      </button>
    </div>
  {/if}
</div>
