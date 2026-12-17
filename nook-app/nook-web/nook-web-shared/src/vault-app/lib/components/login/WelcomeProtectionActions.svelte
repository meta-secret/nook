<script lang="ts">
  import { ChevronDown, ChevronRight, Fingerprint, KeyRound, SlidersHorizontal, TextCursorInput } from '@lucide/svelte'
  import { onMount, untrack, type Snippet } from 'svelte'
  import { focusAfterRender } from './focus-after-render'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let {
    vault,
    disabled,
    registrationIncomplete,
    openExistingVault,
    returning = $bindable(false),
    onCreate,
    onExisting,
    onWordPin,
    restoreWordPinFocus = false,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
    openExistingVault?: Snippet<[closeOptions?: () => void]>
    returning?: boolean
    onCreate: () => void
    onExisting: () => void
    onWordPin: () => void
    restoreWordPinFocus?: boolean
  } = $props()

  let optionsOpen = $state(untrack(() => restoreWordPinFocus))
  const row = 'h-auto min-h-12 w-full justify-start gap-3 whitespace-normal rounded-none px-3 text-start focus-visible:ring-inset focus-visible:ring-offset-0'

  onMount(() => {
    if (restoreWordPinFocus) void focusAfterRender('device-protection-word-pin-choice')
  })
</script>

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
    {@render openExistingVault?.(() => { optionsOpen = false })}
    <div>
      <Button
        variant="plain"
        class="group flex min-h-[3.25rem] w-full items-center gap-3 px-4 py-2 text-start text-base font-medium hover:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
        data-testid="device-protection-options-toggle"
        aria-expanded={optionsOpen}
        aria-controls={registrationIncomplete ? 'other-setup-choices' : 'device-protection-options'}
        {disabled}
        onclick={() => {
          returning = false
          optionsOpen = !optionsOpen
        }}
      >
        <SlidersHorizontal class="size-5 shrink-0" aria-hidden="true" />
        <span>{vault.t(I18N_KEYS.FirstRunOtherSetupOptions)}</span>
        <ChevronDown class="ms-auto size-4 shrink-0 group-aria-expanded:rotate-180" aria-hidden="true" />
      </Button>
      <div
        id="device-protection-options"
        data-testid="device-protection-options"
        class="border-t border-border bg-muted/30"
        hidden={!optionsOpen && !registrationIncomplete}
      >
        <Button
          variant="ghost"
          class={row}
          id="device-protection-use-existing-choice"
          data-testid="device-protection-use-existing-choice"
          aria-labelledby="existing-passkey-label"
          aria-describedby="existing-passkey-hint"
          {disabled}
          onclick={() => {
            // Keep the focus target visible when the gate clears the retry status.
            optionsOpen = true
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
        <div id="other-setup-choices" class="border-t border-border" hidden={!optionsOpen}>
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
      </div>
    </div>
  </div>
</form>

<style>
  @media (width < 40rem) {
    form :global(button) {
      font-size: 1rem;
    }
  }
</style>
