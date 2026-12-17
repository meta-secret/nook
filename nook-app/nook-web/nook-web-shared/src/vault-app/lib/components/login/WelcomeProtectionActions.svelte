<script lang="ts">
  import { ChevronDown, ChevronRight, Fingerprint, KeyRound, SlidersHorizontal, TextCursorInput } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'

  let {
    vault,
    disabled,
    registrationIncomplete,
    expanded = $bindable(false),
    onCreate,
    onExisting,
    onWordPin,
    onReturning,
    enrollmentFields,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
    expanded: boolean
    onCreate: () => void
    onExisting: () => void
    onWordPin: () => void
    onReturning: () => void
    enrollmentFields: Snippet
  } = $props()

  let passkeyOptionsOpen = $state(false)
  let settingsOpen = $state(false)
  const segment = 'flex min-h-11 items-center justify-center hover:bg-primary-foreground/10 focus-visible:outline-2 focus-visible:-outline-offset-4 focus-visible:outline-primary-foreground disabled:opacity-50'
  const row = 'h-auto min-h-11 w-full justify-start whitespace-normal text-start focus-visible:ring-inset'
</script>

{#snippet existingPasskey()}
  <Button
    variant={registrationIncomplete ? 'outline' : 'ghost'}
    class={registrationIncomplete ? 'h-auto min-h-11 whitespace-normal' : row}
    id="device-protection-use-existing-choice"
    data-testid="device-protection-use-existing-choice"
    {disabled}
    onclick={() => {
      // When the gate clears the status, keep the focus target visible in its panel.
      expanded = false
      passkeyOptionsOpen = true
      onExisting()
    }}
  >
    <KeyRound aria-hidden="true" />
    {vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}
  </Button>
{/snippet}

<form
  class="mx-auto mt-4 grid w-full max-w-sm grid-cols-1 gap-2"
  aria-labelledby="passwordless-login-heading"
  data-testid="device-protection-enrollment-form"
  onsubmit={(event) => event.preventDefault()}
>
  <div class="purpose space-y-1 text-center">
    <h2 id="passwordless-login-heading" class="text-lg font-semibold leading-tight">
      {vault.t(I18N_KEYS.FirstRunPasswordlessLogin)}
    </h2>
    <p id="create-vault-hint" class="text-sm text-balance text-muted-foreground">
      <strong class="block font-bold">{vault.t(I18N_KEYS.FirstRunNoPassword)}</strong>{' '}
      {vault.t(I18N_KEYS.FirstRunPasskeyExplanation)}
    </p>
  </div>
  {#if registrationIncomplete}
    <p id="passkey-incomplete" data-testid="passkey-incomplete" role="status" class="text-center text-sm">
      {vault.t(I18N_KEYS.FirstRunPasskeyIncomplete)}
    </p>
  {/if}
  <div class="actions flex flex-wrap gap-2">
    <div class="nk-steel flex max-w-full grow basis-[max-content] bg-primary text-[0.8125rem] font-medium text-primary-foreground">
      <Button
        variant="plain"
        type="button"
        class="{segment} grow gap-1.5 px-2 py-2"
        id="device-protection-setup-btn"
        data-testid="device-protection-setup-btn"
        aria-describedby={registrationIncomplete ? 'passkey-incomplete' : 'create-vault-hint'}
        {disabled}
        onclick={() => {
          if (!disabled) onCreate()
        }}
      >
        <Fingerprint class="size-4 shrink-0" aria-hidden="true" />
        {vault.t(registrationIncomplete ? I18N_KEYS.FirstRunRetryPasskey : I18N_KEYS.FirstRunContinueWithPasskey)}
      </Button>
      <Button
        variant="plain"
        type="button"
        class="group {segment} w-11 shrink-0 border-s border-primary-foreground/35"
        data-testid="device-protection-options-toggle"
        aria-label={vault.t(I18N_KEYS.DeviceProtectionOptions)}
        aria-expanded={passkeyOptionsOpen}
        aria-controls="device-protection-options"
        {disabled}
        onclick={() => {
          expanded = false
          passkeyOptionsOpen = !passkeyOptionsOpen
        }}
      >
        <ChevronDown class="size-4 group-aria-expanded:rotate-180" aria-hidden="true" />
      </Button>
    </div>
    <Button
      variant="outline"
      class="group h-auto min-h-11 max-w-full grow basis-[max-content] gap-1 whitespace-normal px-2 text-[0.8125rem] text-muted-foreground"
      id="welcome-more-options"
      data-testid="welcome-more-options"
      aria-expanded={expanded}
      aria-controls="welcome-options"
      {disabled}
      onclick={() => {
        passkeyOptionsOpen = false
        expanded = !expanded
      }}
    >
      {vault.t(I18N_KEYS.SettingsMoreOptions)}
      <ChevronDown class="group-aria-expanded:rotate-180" aria-hidden="true" />
    </Button>
  </div>
  {#if registrationIncomplete}
    {@render existingPasskey()}
  {/if}
  <div
    id="device-protection-options"
    data-testid="device-protection-options"
    class="divide-y divide-border border border-border"
    hidden={!passkeyOptionsOpen}
  >
    {#if !registrationIncomplete}
      {@render existingPasskey()}
    {/if}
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

<style>
  @media (width < 40rem) {
    form {
      margin-top: 0;
      max-width: 26rem;
      gap: 0.75rem;
    }
    .purpose {
      padding-bottom: clamp(0.375rem, 1.5svh, 1rem);
    }
    .purpose h2 {
      margin-bottom: 0.5rem;
      font-size: clamp(1.125rem, 5vw, 1.375rem);
      line-height: 1.25;
      letter-spacing: -0.025em;
      text-wrap: balance;
    }
    .purpose p,
    form :global(button),
    form :global(input) {
      font-size: 1rem;
    }
    .purpose p {
      line-height: 1.5;
    }
    .purpose strong {
      color: var(--foreground);
    }
    .actions {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 0.75rem;
    }
    .actions :global(button) {
      min-height: 3.25rem;
      line-height: 1.25;
    }
    .actions .nk-steel :global(button) {
      min-height: 3.625rem;
      font-weight: 600;
    }
    .actions .nk-steel :global(button:first-child) {
      gap: 0.625rem;
      padding-inline: 0.75rem;
    }
    .actions .nk-steel :global(button:last-child) {
      width: 3.5rem;
    }
    .actions .nk-steel :global(svg) {
      width: 1.25rem;
      height: 1.25rem;
    }
  }
</style>
