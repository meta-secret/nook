<script lang="ts">
  import { ChevronDown, ChevronRight, Fingerprint, KeyRound, Settings2, TextCursorInput } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let {
    vault,
    disabled,
    expanded = $bindable(false),
    onCreate,
    onExisting,
    onWordPin,
    onReturning,
    enrollmentFields,
  }: {
    vault: VaultState
    disabled: boolean
    expanded: boolean
    onCreate: () => void
    onExisting: () => void
    onWordPin: () => void
    onReturning: () => void
    enrollmentFields: Snippet
  } = $props()

  let settingsOpen = $state(false)
  const row = 'h-auto min-h-11 w-full justify-start whitespace-normal text-start focus-visible:ring-inset'
</script>

<form
  class="mx-auto mt-4 grid w-full min-w-0 max-w-sm gap-3"
  aria-label={vault.t(I18N_KEYS.FirstRunCreatePasskey)}
  data-testid="device-protection-enrollment-form"
  onsubmit={(event) => {
    event.preventDefault()
    if (!disabled) onCreate()
  }}
>
  <p id="create-vault-hint" class="text-center text-sm text-balance text-muted-foreground">
    {vault.t(I18N_KEYS.FirstRunFirstDevicePath)}
  </p>
  <Button
    type="submit"
    class="h-auto min-h-11 max-w-full justify-self-center whitespace-normal px-6"
    id="device-protection-setup-btn"
    data-testid="device-protection-setup-btn"
    aria-describedby="create-vault-hint"
    {disabled}
  >
    <Fingerprint aria-hidden="true" />
    {vault.t(I18N_KEYS.FirstRunCreatePasskey)}
  </Button>
  <div class="min-w-0 border border-border">
    <Button
      variant="ghost"
      class="group h-auto min-h-11 w-full whitespace-normal text-muted-foreground focus-visible:ring-inset"
      id="welcome-more-options"
      data-testid="welcome-more-options"
      aria-expanded={expanded}
      aria-controls="welcome-options"
      {disabled}
      onclick={() => (expanded = !expanded)}
    >
      {vault.t(I18N_KEYS.SettingsMoreOptions)}
      <ChevronDown class="group-aria-expanded:rotate-180" aria-hidden="true" />
    </Button>
    <div id="welcome-options" hidden={!expanded} class="divide-y divide-border border-t border-border">
      <Button
        variant="ghost"
        class={row}
        id="welcome-returning"
        data-testid="welcome-returning"
        aria-labelledby="open-vault-label"
        aria-describedby="open-vault-hint"
        {disabled}
        onclick={onReturning}
      >
        <span>
          <span id="open-vault-label">{vault.t(I18N_KEYS.FirstRunAlreadyUseNook)}</span>
          <span class="block text-xs font-normal text-muted-foreground" id="open-vault-hint">
            {vault.t(I18N_KEYS.FirstRunSecondDevicePrompt)}
          </span>
        </span>
        <ChevronRight class="ms-auto" aria-hidden="true" />
      </Button>
      <Button
        variant="ghost"
        class={row}
        id="device-protection-use-existing-choice"
        data-testid="device-protection-use-existing-choice"
        {disabled}
        onclick={onExisting}
      >
        <KeyRound aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}
      </Button>
      <Button
        variant="ghost"
        class={row}
        id="device-protection-word-pin-choice"
        data-testid="device-protection-word-pin-choice"
        {disabled}
        onclick={onWordPin}
      >
        <TextCursorInput aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionWordPinChoice)}
      </Button>
      <Button
        variant="ghost"
        class="group {row}"
        data-testid="device-protection-options-toggle"
        aria-expanded={settingsOpen}
        aria-controls="device-protection-options"
        {disabled}
        onclick={() => (settingsOpen = !settingsOpen)}
      >
        <Settings2 aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionOptions)}
        <ChevronDown class="ms-auto group-aria-expanded:rotate-180" aria-hidden="true" />
      </Button>
      <div
        id="device-protection-options"
        data-testid="device-protection-options"
        class="space-y-4 p-4 text-start"
        hidden={!settingsOpen}
      >
        {@render enrollmentFields()}
      </div>
    </div>
  </div>
</form>
