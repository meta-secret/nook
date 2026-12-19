<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Lock } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { StatusMark, StatusTag, StatusTone } from '$lib/components/ui/status-tag'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringCardStatus, type KeyringCardView } from './keyring-card-model'
  import { KEYRING_KEY_KIND_ICONS, KeyringCardLabels } from './keyring-card-labels'
  import VaultActivityStatus from './VaultActivityStatus.svelte'

  let { vault, card, preview, children }: {
    vault: VaultState
    card: KeyringCardView
    preview: boolean
    children: Snippet
  } = $props()

  const live = $derived(card.status === KeyringCardStatus.Unlocked)
  const labels = $derived(new KeyringCardLabels(vault))
  const statusLabel = $derived(labels.status(card.status))
  const keysLine = $derived(labels.keys(card))
  const KeyIcon = $derived(KEYRING_KEY_KIND_ICONS[card.keyKind])
</script>

{#snippet unlockedStatus()}
  <StatusTag
    tone={StatusTone.Success}
    label={statusLabel}
    title={vault.t(I18N_KEYS.WorkspaceStatusUnlockedTitle)}
    testId="keyring-card-status"
  />
{/snippet}

<!-- Name and state on one line; the badge says how the keyring unlocks
     (its key count in its title), and its ID, three words, tells keyrings
     apart: every device of a keyring shows the same ones. -->
<header
  class="@container relative flex flex-wrap items-center gap-3 px-4 py-3.5 sm:px-5"
>
  <span class="relative inline-flex flex-none" title={keysLine}>
    <span class="nk-monogram" aria-hidden="true">
      {card.monogram}
    </span>
    <span
      class="nk-key-badge"
      aria-hidden="true"
      data-testid="keyring-card-key-kind"
      data-key-kind={card.keyKind}
    >
      <KeyIcon class="size-3" />
    </span>
  </span>
  <div class="min-w-0 flex-1 pr-1">
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      <h3
        class="min-w-0 truncate text-base font-semibold tracking-tight text-foreground"
        data-testid="keyring-card-label"
      >
        {card.label || vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
      </h3>
      <span class="sr-only" data-testid="keyring-card-keys"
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
            testId="keyring-card-status"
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
        data-testid="keyring-card-words"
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
