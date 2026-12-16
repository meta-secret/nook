<script lang="ts">
  import { ChevronDown, ChevronRight, Fingerprint, KeyRound, TextCursorInput } from '@lucide/svelte'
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
  const segment = 'flex min-h-11 items-center justify-center hover:bg-primary-foreground/10 focus-visible:outline-2 focus-visible:-outline-offset-4 focus-visible:outline-primary-foreground disabled:opacity-50'
  const row = 'h-auto min-h-11 w-full justify-start whitespace-normal text-start focus-visible:ring-inset'
</script>

<form
  class="mx-auto mt-4 grid w-full max-w-sm grid-cols-1 gap-2"
  aria-label={vault.t(I18N_KEYS.FirstRunCreatePasskey)}
  data-testid="device-protection-enrollment-form"
  onsubmit={(event) => {
    event.preventDefault()
    if (!disabled) onCreate()
  }}
>
  <p id="create-vault-hint" class="mb-1 text-center text-sm text-balance text-muted-foreground">
    {vault.t(I18N_KEYS.FirstRunFirstDevicePath)}
  </p>
  <div class="flex flex-wrap gap-2">
    <div class="nk-steel flex max-w-full grow basis-[max-content] bg-primary text-sm font-medium text-primary-foreground">
      <Button
        variant="plain"
        type="submit"
        class="{segment} grow gap-1.5 px-2.5 py-2"
        id="device-protection-setup-btn"
        data-testid="device-protection-setup-btn"
        aria-describedby="create-vault-hint"
        {disabled}
      >
        <Fingerprint class="size-4 shrink-0" aria-hidden="true" />
        {vault.t(I18N_KEYS.FirstRunCreatePasskey)}
      </Button>
      <Button
        variant="plain"
        type="button"
        class="group {segment} w-11 shrink-0 border-s border-primary-foreground/35"
        data-testid="device-protection-options-toggle"
        aria-label={vault.t(I18N_KEYS.DeviceProtectionOptions)}
        aria-expanded={settingsOpen}
        aria-controls="device-protection-options"
        {disabled}
        onclick={() => {
          expanded = false
          settingsOpen = !settingsOpen
        }}
      >
        <ChevronDown class="size-4 group-aria-expanded:rotate-180" aria-hidden="true" />
      </Button>
    </div>
    <Button
      variant="outline"
      class="group h-auto min-h-11 max-w-full grow basis-[max-content] gap-1.5 whitespace-normal px-2.5 text-muted-foreground"
      id="welcome-more-options"
      data-testid="welcome-more-options"
      aria-expanded={expanded}
      aria-controls="welcome-options"
      {disabled}
      onclick={() => {
        settingsOpen = false
        expanded = !expanded
      }}
    >
      {vault.t(I18N_KEYS.SettingsMoreOptions)}
      <ChevronDown class="group-aria-expanded:rotate-180" aria-hidden="true" />
    </Button>
  </div>
  <div
    id="device-protection-options"
    data-testid="device-protection-options"
    class="space-y-4 border border-border p-4 text-start"
    hidden={!settingsOpen}
  >
    {@render enrollmentFields()}
  </div>
  <div id="welcome-options" hidden={!expanded} class="divide-y divide-border border border-border">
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
  </div>
</form>
