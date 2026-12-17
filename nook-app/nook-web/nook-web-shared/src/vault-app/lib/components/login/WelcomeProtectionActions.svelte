<script lang="ts">
  import { ChevronDown, ChevronRight, Fingerprint, KeyRound, TextCursorInput } from '@lucide/svelte'
  import { onMount, untrack } from 'svelte'
  import { focusAfterRender } from './focus-after-render'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let {
    vault,
    disabled,
    registrationIncomplete,
    onCreate,
    onExisting,
    onWordPin,
    restoreWordPinFocus = false,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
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
  <p id="device-key-warning" class="mx-auto mb-2 max-w-[32ch] text-center text-sm text-balance text-muted-foreground">
    {vault.t(I18N_KEYS.FirstRunDeviceKeyLoss)}
  </p>
  {#if registrationIncomplete}
    <p id="passkey-incomplete" data-testid="passkey-incomplete" role="status" class="mb-1 text-center text-sm">
      {vault.t(I18N_KEYS.FirstRunPasskeyIncomplete)}
    </p>
  {/if}
  <Button
    class="h-auto min-h-12 w-full gap-2.5 whitespace-normal rounded-none px-3 py-3 font-semibold max-sm:min-h-14 [&_svg]:size-5"
    id="device-protection-setup-btn"
    data-testid="device-protection-setup-btn"
    aria-describedby={registrationIncomplete ? 'passkey-incomplete' : 'passwordless-login-hint device-key-warning'}
    {disabled}
    onclick={() => {
      if (!disabled) onCreate()
    }}
  >
    <Fingerprint aria-hidden="true" />
    {vault.t(registrationIncomplete ? I18N_KEYS.FirstRunRetryPasskey : I18N_KEYS.FirstRunContinueWithPasskey)}
  </Button>
  <Button
    variant="ghost"
    class="group h-auto min-h-11 justify-self-center whitespace-normal px-3 text-muted-foreground"
    data-testid="device-protection-options-toggle"
    aria-expanded={optionsOpen}
    aria-controls={registrationIncomplete ? 'other-setup-choices' : 'device-protection-options'}
    {disabled}
    onclick={() => (optionsOpen = !optionsOpen)}
  >
    {vault.t(I18N_KEYS.FirstRunOtherSetupOptions)}
    <ChevronDown class="group-aria-expanded:rotate-180" aria-hidden="true" />
  </Button>
  <div
    id="device-protection-options"
    data-testid="device-protection-options"
    class="border border-border"
    hidden={!optionsOpen && !registrationIncomplete}
  >
    <Button
      variant="ghost"
      class={row}
      id="device-protection-use-existing-choice"
      data-testid="device-protection-use-existing-choice"
      {disabled}
      onclick={() => {
        // Keep the focus target visible when the gate clears the retry status.
        optionsOpen = true
        onExisting()
      }}
    >
      <KeyRound aria-hidden="true" />
      {vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}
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
</form>

<style>
  @media (width < 40rem) {
    form :global(button) {
      font-size: 1rem;
    }
  }
</style>
