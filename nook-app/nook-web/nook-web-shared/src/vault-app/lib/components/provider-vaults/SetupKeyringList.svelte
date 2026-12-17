<!--
The keyrings a sync provider holds, as setup shows them: one card each,
with the one action Rust decided from this browser's key. A member
continues; anyone else asks to join; a join already asked can be checked
again. A keyring with recovery passphrases also offers recovering with one,
as a quieter link, where setup allows it. The keyring this browser already
holds has no action: the step's own button saves it there. Picking runs at
once: there is no plan to apply.
-->
<script lang="ts">
  import { ArrowRight, KeyRound, RefreshCw, Send } from '@lucide/svelte'
  import type { ProviderKeyringChoice } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import KeyringDetails from './KeyringDetails.svelte'
  import KeyringCardHeader from '$lib/components/provider-vaults/KeyringCardHeader.svelte'
  import { KeyringCardTag } from '$lib/components/provider-vaults/keyring-card-tag'
  import { repeatedKeyringNames, type CompactKeyringCard } from '$lib/components/provider-vaults/keyring-plan.svelte'
  import {
    SetupKeyringOffer,
    setupKeyringOffer,
    SetupRecoveryKind,
    recoverableWithPassphrase,
    type SetupRecovery,
  } from '$lib/components/provider-vaults/setup-keyring-offer'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    choices,
    guided = false,
    working,
    disabled = false,
    onContinue,
    onAskToJoin,
    onCheck,
    recovery,
    compact,
  }: {
    vault: VaultState
    guided?: boolean
    choices: readonly ProviderKeyringChoice[]
    /** The keyring an action runs for; empty while none runs. */
    working: string
    /** Another action on the page runs. */
    disabled?: boolean
    onContinue: (choice: ProviderKeyringChoice) => void | Promise<void>
    /** Whether a keyring with recovery passphrases offers recovering with
     * one beside joining. */
    recovery: SetupRecovery
    onAskToJoin: (choice: ProviderKeyringChoice) => void | Promise<void>
    /** Read a join this browser already asked for again. */
    onCheck: (choice: ProviderKeyringChoice) => void | Promise<void>
    compact?: CompactKeyringCard
  } = $props()

  const receiverNames = $derived(guided ? repeatedKeyringNames(choices) : false)

  const busy = $derived(disabled || working !== '' || vault.isVerifying)

</script>

<div class="space-y-3" data-testid="setup-keyring-list">
  {#each choices as choice (choice.keyring.keyringId)}
    {@const running = working === choice.keyring.keyringId}
    {@const offered = setupKeyringOffer(choice)}
    <section
      class={guided ? 'receiver-keyring' : 'space-y-3 rounded-[var(--button-radius-compact)] bg-card px-4 py-3'}
      data-testid="setup-keyring"
      data-keyring-id={choice.keyring.keyringId}
      data-setup={choice.setup.kind}
    >
      <KeyringCardHeader
        {vault}
        {choice}
        tag={KeyringCardTag.Setup}
        {receiverNames}
        compact={!!compact}
      />
      {#if offered === SetupKeyringOffer.Continue}
        <Button
          type="button"
          size="sm"
          variant={guided ? 'outline' : 'default'}
          class={compact ? 'w-full' : ''}
          data-testid="setup-keyring-continue"
          disabled={busy}
          onclick={() => void onContinue(choice)}
        >
          {#if running}
            <RefreshCw class="size-4 animate-spin" />
          {:else}
            <ArrowRight class="size-4" />
          {/if}
          {vault.t(I18N_KEYS.FirstRunIdentityContinue)}
        </Button>
      {:else if offered === SetupKeyringOffer.Join}
        <Button
          type="button"
          size="sm"
          variant="outline"
          class={compact ? 'w-full' : ''}
          data-testid="setup-keyring-join"
          disabled={busy}
          onclick={() => void onAskToJoin(choice)}
        >
          {#if running}
            <RefreshCw class="size-4 animate-spin" />
          {:else}
            <Send class="size-4" />
          {/if}
          {vault.t(I18N_KEYS.FirstRunIdentityJoin)}
        </Button>
      {:else if offered === SetupKeyringOffer.Check}
        <Button
          type="button"
          size="sm"
          variant="outline"
          class={compact ? 'w-full' : ''}
          data-testid="setup-keyring-check"
          disabled={busy}
          onclick={() => void onCheck(choice)}
        >
          {#if running}
            <RefreshCw class="size-4 animate-spin" />
          {/if}
          {vault.t(I18N_KEYS.FirstRunJoinCheck)}
        </Button>
      {/if}
      {#if recovery.kind === SetupRecoveryKind.Offered && recoverableWithPassphrase(choice)}
        {@const onRecover = recovery.onRecover}
        <Button
          variant="muted-link"
          class="flex items-center gap-1.5"
          data-testid="setup-keyring-recover"
          disabled={busy}
          onclick={() => onRecover(choice)}
        >
          <KeyRound class="size-3.5" aria-hidden="true" />
          {vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction)}
        </Button>
      {/if}
      {@render compact?.reveal(choice)}
      <KeyringDetails
        {vault}
        devices={choice.details.devices}
        vaults={choice.details.vaults}
      />
    </section>
  {/each}
</div>
