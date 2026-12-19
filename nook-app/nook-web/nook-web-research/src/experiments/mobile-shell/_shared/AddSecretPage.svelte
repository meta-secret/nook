<!-- Add a secret as its own page: the kind as boxed tiles, the fields that
kind needs, the vault when there is a choice, and Save docked at the bottom. -->
<script lang="ts">
  import { Check } from '@lucide/svelte'
  import { untrack } from 'svelte'
  import { cn } from '$lib/utils'
  import Heading from './Heading.svelte'
  import { SecretKind, type Secret, type VaultId } from './model'
  import { kinds, vaultById } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  let kind = $state<SecretKind>(SecretKind.Login)
  let name = $state('')
  let user = $state('')
  let value = $state('')
  /** Starts on the open vault; the page owns the choice from then on. */
  let vaultId = $state<VaultId>(untrack(() => shell.vaultId))

  const valueLabel = $derived(
    kind === SecretKind.Login
      ? 'Password'
      : kind === SecretKind.SshKey
        ? 'Private key'
        : kind === SecretKind.ApiKey
          ? 'Key'
          : 'Note',
  )
  const multiline = $derived(
    kind === SecretKind.SshKey || kind === SecretKind.Note,
  )
  const target = $derived(vaultById[vaultId])
  const ready = $derived(name.trim() !== '')

  function save(): void {
    const secret: Secret = {
      id: `new-${Date.now()}`,
      vaultId: target.id,
      kind,
      name: name.trim(),
      detail: kind === SecretKind.Login && user ? user : 'Added just now',
    }
    shell.add(secret)
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-6">
    <Heading eyebrow="New secret" title="Add a secret" />

    <div class="grid grid-cols-4 gap-1.5" role="group" aria-label="Kind">
      {#each kinds as entry (entry.kind)}
        {@const picked = entry.kind === kind}
        <button
          type="button"
          class={cn(
            mobile.choice,
            'min-h-16 flex-col gap-1.5 px-1 text-[12px]',
            picked ? mobile.picked : mobile.unpicked,
          )}
          aria-pressed={picked}
          data-testid="kind-{entry.kind}"
          onclick={() => (kind = entry.kind)}
        >
          <entry.icon class="size-[18px]" aria-hidden="true" />
          {entry.label}
        </button>
      {/each}
    </div>

    <div class="mt-6 space-y-4">
      <label class="block">
        <span class={mobile.field}>Name</span>
        <input
          class={mobile.input}
          placeholder="GitHub"
          data-testid="field-name"
          bind:value={name}
        />
      </label>
      {#if kind === SecretKind.Login}
        <label class="block">
          <span class={mobile.field}>Username</span>
          <input
            class={mobile.input}
            autocomplete="off"
            data-testid="field-user"
            bind:value={user}
          />
        </label>
      {/if}
      <label class="block">
        <span class={mobile.field}>{valueLabel}</span>
        {#if multiline}
          <textarea
            class={cn(
              mobile.input,
              'h-28 resize-none py-3 font-mono text-[13px]',
            )}
            data-testid="field-value"
            bind:value></textarea>
        {:else}
          <input
            class={cn(mobile.input, 'font-mono')}
            type="password"
            autocomplete="off"
            data-testid="field-value"
            bind:value
          />
        {/if}
      </label>
    </div>

    {#if shell.vaults.length > 1}
      <p class="{mobile.field} mt-6">Vault</p>
      <div class="mt-1.5 flex flex-wrap gap-2" role="group" aria-label="Vault">
        {#each shell.vaults as vault (vault.id)}
          {@const picked = vault.id === target.id}
          <button
            type="button"
            class={cn(mobile.choice, picked ? mobile.picked : mobile.unpicked)}
            aria-pressed={picked}
            data-testid="add-vault-{vault.id}"
            onclick={() => (vaultId = vault.id)}
          >
            {vault.name}
          </button>
        {/each}
      </div>
    {/if}
  </div>
  <div class={mobile.dock}>
    <button
      type="button"
      class={mobile.lead}
      disabled={!ready}
      data-testid="save-secret"
      onclick={save}
    >
      <Check class="size-5" aria-hidden="true" /> Save to {target.name}
    </button>
  </div>
</div>
