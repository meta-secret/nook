<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Asterisk, Fingerprint, Lock } from '@lucide/svelte'
  import { VaultCountMessage, vault_count_message_key } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { StatusMark, StatusTag, StatusTone } from '$lib/components/ui/status-tag'
  import type { VaultState } from '$lib/vault.svelte'
  import { IdentityCardStatus, IdentityKeyKind, type IdentityCardView } from './identity-card-model'
  import { keyLabels, statusLabels } from './identity-card-labels'
  import VaultActivityStatus from './VaultActivityStatus.svelte'

  let { vault, card, preview, children }: {
    vault: VaultState
    card: IdentityCardView
    preview: boolean
    children: Snippet
  } = $props()

  const live = $derived(card.status === IdentityCardStatus.Unlocked)
  const statusLabel = $derived(vault.t(statusLabels[card.status]))
  const keysLine = $derived.by(() => {
    const countRequest: Parameters<typeof vault.t>[0] = {
      key: vault_count_message_key(VaultCountMessage.KeyringKeys, card.keyCount),
      replacements: { count: String(card.keyCount) },
    }
    const summary: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceKeyKindSummary,
      replacements: { kind: vault.t(keyLabels[card.keyKind]), quantity: vault.t(countRequest) },
    }
    return vault.t(summary)
  })
</script>

{#snippet unlockedStatus()}
  <StatusTag
    tone={StatusTone.Success}
    label={statusLabel}
    title={vault.t(I18N_KEYS.WorkspaceStatusUnlockedTitle)}
    testId="identity-card-status"
  />
{/snippet}

<!-- Name and state on one line; the badge says how the identity unlocks
     (its key count in its title), and its ID, three words, tells keyrings
     apart: every device of a keyring shows the same ones. -->
<header
  class="@container relative flex flex-wrap items-center gap-3 px-4 py-3.5 sm:px-5"
>
  <span class="relative inline-flex flex-none" title={keysLine}>
    <span class="nk-monogram" aria-hidden="true">
      {card.monogram}
    </span>
    <span class="nk-key-badge" aria-hidden="true">
      {#if card.keyKind === IdentityKeyKind.Pin}
        <Asterisk class="size-3" />
      {:else}
        <Fingerprint class="size-3" />
      {/if}
    </span>
  </span>
  <div class="min-w-0 flex-1 pr-1">
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      <h3
        class="min-w-0 truncate text-base font-semibold tracking-tight text-foreground"
        data-testid="identity-card-label"
      >
        {card.label || vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
      </h3>
      <span class="sr-only" data-testid="identity-card-keys"
        >{keysLine}</span
      >
      <span class="flex flex-none items-center">
        {#if live && !preview}
          <VaultActivityStatus {vault} idle={unlockedStatus} />
        {:else if live}
          {@render unlockedStatus()}
        {:else}
          <StatusTag
            mark={StatusMark.Icon}
            label={statusLabel}
            testId="identity-card-status"
          >
            {#snippet icon()}
              <Lock class="size-3" aria-hidden="true" />
            {/snippet}
          </StatusTag>
        {/if}
      </span>
    </div>
    {#if card.fingerprint.length > 0}
      <p
        class="nk-fingerprint mt-1 flex items-center gap-1.5"
        title={vault.t(I18N_KEYS.WorkspaceFingerprintTitle)}
        data-testid="identity-card-words"
      >
        <span class="nk-fingerprint-label"
          >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}</span
        >
        <span class="truncate">{card.fingerprint.join('-')}</span>
      </p>
    {/if}
  </div>
  {@render children()}
</header>
