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
    onCreate,
    onExisting,
    onWordPin,
    restoreWordPinFocus = false,
    enrollmentFields,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
    onCreate: () => void
    onExisting: () => void
    onWordPin: () => void
    restoreWordPinFocus?: boolean
    enrollmentFields: Snippet
  } = $props()

  let optionsOpen = $state(untrack(() => restoreWordPinFocus))
  let settingsOpen = $state(false)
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
  <h2
    id="passwordless-login-heading"
    class="mb-1 text-center text-xl leading-6 font-semibold tracking-tight text-balance max-[390px]:text-lg max-[390px]:leading-6"
  >
    {vault.t(I18N_KEYS.FirstRunPasswordlessLogin)}
  </h2>
  <p id="create-vault-hint" class="mb-2 text-center text-sm text-balance text-muted-foreground max-sm:text-base">
    <strong class="block font-semibold text-foreground">{vault.t(I18N_KEYS.FirstRunNoPassword)}</strong>{' '}
    {vault.t(I18N_KEYS.FirstRunPasskeyExplanation)}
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
    aria-describedby={registrationIncomplete ? 'passkey-incomplete' : 'create-vault-hint'}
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
    <div id="other-setup-choices" class="divide-y divide-border border-t border-border" hidden={!optionsOpen}>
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
      <Button
        variant="ghost"
        type="button"
        class="group {row}"
        id="device-protection-settings-toggle"
        data-testid="device-protection-settings-toggle"
        aria-expanded={settingsOpen}
        aria-controls="device-protection-settings"
        {disabled}
        onclick={() => (settingsOpen = !settingsOpen)}
      >
        <SlidersHorizontal aria-hidden="true" />
        {vault.t(I18N_KEYS.FirstRunPasskeySettings)}
        <ChevronDown class="ms-auto group-aria-expanded:rotate-180" aria-hidden="true" />
      </Button>
      <div id="device-protection-settings" class="space-y-4 p-4 text-start" hidden={!settingsOpen}>
        {@render enrollmentFields()}
      </div>
    </div>
  </div>
</form>

<style>
  @media (width < 40rem) {
    form :global(button),
    form :global(input) {
      font-size: 1rem;
    }
  }
</style>
