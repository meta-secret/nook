<!-- The keyring is locked in this browser: the Passphrase unlocks it, and the
passkey is the smaller alternative. -->
<script lang="ts">
  import { Fingerprint, LockOpen } from '@lucide/svelte'
  import Avatar from '../../keyring-onboarding/setup/Avatar.svelte'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  let passphrase = $state('')

  function unlock(): void {
    passphrase = ''
    shell.unlock()
  }
</script>

<div class="flex min-h-0 flex-1 flex-col" data-testid="locked">
  <div class="flex flex-1 flex-col justify-center px-5">
    <Avatar words={shell.keyring.words} name={shell.keyring.name} size={52} />
    <p class="mt-5 {mobile.eyebrow}">Locked</p>
    <h1 class={mobile.title}>{shell.keyring.name}</h1>
    <label class="mt-6 block">
      <span class={mobile.field}>Passphrase</span>
      <input
        class={mobile.input}
        type="password"
        autocomplete="current-password"
        data-testid="field-passphrase"
        bind:value={passphrase}
      />
    </label>
  </div>
  <div class="{mobile.dock} flex flex-col gap-2.5">
    <button
      type="button"
      class={mobile.lead}
      disabled={passphrase === ''}
      data-testid="unlock"
      onclick={unlock}
    >
      <LockOpen class="size-5" aria-hidden="true" /> Unlock
    </button>
    <button
      type="button"
      class="{mobile.alt} min-w-40 self-center"
      data-testid="unlock-passkey"
      onclick={unlock}
    >
      <Fingerprint class="size-3.5" aria-hidden="true" /> Use passkey
    </button>
  </div>
</div>
