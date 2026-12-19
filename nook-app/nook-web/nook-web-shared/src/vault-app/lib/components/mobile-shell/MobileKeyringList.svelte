<!--
The keyrings sheet's content: this browser's keyrings, the current one
checked, then creating or joining another. Choosing another keyring switches
this browser to it, as Use keyring does on the desktop hub.
-->
<script lang="ts">
  import { Check, LogIn, Plus } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import { KeyringCardLabels } from '$lib/components/keyrings/keyring-card-labels'
  import { KeyringSwitch } from '$lib/components/keyrings/keyring-switch'
  import {
    KeyringCardStatus,
    type KeyringCardView,
  } from '$lib/components/keyrings/keyring-card-model'

  let {
    vault,
    cards,
    onNewKeyring,
    onJoinKeyring,
    onClose,
  }: {
    vault: VaultState
    cards: readonly KeyringCardView[]
    onNewKeyring: () => void
    onJoinKeyring: () => void
    onClose: () => void
  } = $props()

  const labels = $derived(new KeyringCardLabels(vault))
  const busy = $derived(vault.keyringTransitionPending)

  function choose(card: KeyringCardView): void {
    onClose()
    if (card.current) return
    void new KeyringSwitch(vault).to(card.keyringId)
  }

  function label(card: KeyringCardView): string {
    return card.label || vault.t(I18N_KEYS.WorkspaceIdentityFallback)
  }
</script>

{#if cards.length > 0}
  <ul class="grid" data-testid="mobile-keyring-list">
    {#each cards as card (card.keyringId)}
      <li class="contents">
        <Button
          variant="plain"
          class="nk-phone-row"
          data-testid="mobile-keyring-option"
          data-keyring-id={card.keyringId}
          data-status={card.status}
          aria-pressed={card.current}
          disabled={busy || card.status === KeyringCardStatus.Elsewhere}
          onclick={() => choose(card)}
        >
          <span class="nk-monogram nk-monogram-sm" aria-hidden="true">
            {card.monogram}
          </span>
          <span class="grid min-w-0 flex-1">
            <span class="truncate font-medium">{label(card)}</span>
            <span class="text-xs text-muted-foreground">
              {labels.status(card.status)}
            </span>
          </span>
          {#if card.current}<Check
              class="size-4 shrink-0"
              aria-hidden="true"
            />{/if}
        </Button>
      </li>
    {/each}
  </ul>
{/if}
<div class="grid">
  <Button
    variant="plain"
    class="nk-phone-row"
    data-testid="mobile-keyring-create"
    disabled={busy}
    onclick={onNewKeyring}
  >
    <Plus class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
    {vault.t(I18N_KEYS.WorkspaceCreateIdentity)}
  </Button>
  <Button
    variant="plain"
    class="nk-phone-row"
    data-testid="mobile-keyring-join"
    disabled={busy}
    onclick={onJoinKeyring}
  >
    <LogIn class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
    {vault.t(I18N_KEYS.WorkspaceJoinIdentity)}
  </Button>
</div>
