<script lang="ts">
  import { ChevronRight, Fingerprint, KeyRound, SlidersHorizontal, TextCursorInput } from '@lucide/svelte'
  import { untrack, type Snippet } from 'svelte'
  import WelcomeActionSheet from './WelcomeActionSheet.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let {
    vault,
    disabled,
    registrationIncomplete,
    openExistingVault,
    returning = false,
    onCreate,
    onExisting,
    onWordPin,
    restoreWordPinFocus = false,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
    openExistingVault?: Snippet
    returning?: boolean
    onCreate: () => void
    onExisting: () => void
    onWordPin: () => void
    restoreWordPinFocus?: boolean
  } = $props()

  let optionsOpen = $state(untrack(() => restoreWordPinFocus))
  const row = 'h-auto min-h-14 w-full justify-start text-base gap-3 whitespace-normal rounded-none px-3 text-start focus-visible:ring-inset focus-visible:ring-offset-0'
</script>

{#snippet savedPasskey()}
  <Button
    variant="ghost"
    class={row}
    id="device-protection-use-existing-choice"
    data-testid="device-protection-use-existing-choice"
    aria-labelledby="existing-passkey-label"
    aria-describedby="existing-passkey-hint"
    {disabled}
    onclick={() => {
      optionsOpen = false
      onExisting()
    }}
  >
    <KeyRound aria-hidden="true" />
    <span>
      <span id="existing-passkey-label">{vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}</span>
      <span id="existing-passkey-hint" class="block text-sm font-normal text-muted-foreground">
        {vault.t(I18N_KEYS.FirstRunExistingPasskeyHint)}
      </span>
    </span>
  </Button>
{/snippet}

<form
  class="mx-auto grid w-full max-w-sm grid-cols-1 gap-1 max-sm:max-w-[26rem]"
  aria-label={vault.t(I18N_KEYS.FirstRunNewVault)}
  data-testid="device-protection-enrollment-form"
  onsubmit={(event) => event.preventDefault()}
>
  {#if registrationIncomplete}
    <p id="passkey-incomplete" data-testid="passkey-incomplete" role="status" class="mb-1 text-center text-sm">
      {vault.t(I18N_KEYS.FirstRunPasskeyIncomplete)}
    </p>
  {/if}
  <Button
    variant="plain"
    class="mb-3 flex min-h-14 w-full items-center justify-center gap-2.5 bg-primary px-3 py-3 font-semibold text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
    id="device-protection-setup-btn"
    data-testid="device-protection-setup-btn"
    aria-describedby={registrationIncomplete ? 'passkey-incomplete' : 'passwordless-login-hint'}
    {disabled}
    onclick={() => {
      if (!disabled) onCreate()
    }}
  >
    <Fingerprint size={20} aria-hidden="true" />
    {vault.t(registrationIncomplete ? I18N_KEYS.FirstRunRetryPasskey : I18N_KEYS.FirstRunCreateMyVault)}
  </Button>
  <div class="divide-y divide-border border border-border" data-testid="welcome-accordion">
    {@render openExistingVault?.()}
    <WelcomeActionSheet
      {vault}
      id="device-protection-options"
      launcher="device-protection-options-toggle"
      title={vault.t(I18N_KEYS.FirstRunOtherSetupOptions)}
      bind:open={optionsOpen}
      {disabled}
      initialFocus={restoreWordPinFocus ? 'device-protection-word-pin-choice' : 'device-protection-use-existing-choice'}
    >
      {#snippet icon()}<SlidersHorizontal class="size-5 shrink-0" aria-hidden="true" />{/snippet}
      <div class="divide-y divide-border border-t border-border">
        {@render savedPasskey()}
        <Button
          variant="ghost"
          class={row}
          id="device-protection-word-pin-choice"
          data-testid="device-protection-word-pin-choice"
          {disabled}
          onclick={onWordPin}
        >
          <TextCursorInput class="text-muted-foreground" aria-hidden="true" />
          {vault.t(I18N_KEYS.DeviceProtectionWordPinChoice)}
          <ChevronRight class="ms-auto text-muted-foreground" aria-hidden="true" />
        </Button>
      </div>
    </WelcomeActionSheet>
  </div>
  {#if registrationIncomplete && !optionsOpen && !returning}
    {@render savedPasskey()}
  {/if}
</form>
