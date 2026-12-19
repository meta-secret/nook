<script lang="ts">
  import { Fingerprint, KeyRound, TextCursorInput } from '@lucide/svelte'
  import { onMount, type Snippet } from 'svelte'
  import { focusAfterRender } from './focus-after-render'
  import WelcomeActionCard from './WelcomeActionCard.svelte'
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
    onDevicePassphrase,
    restoreDevicePassphraseFocus = false,
  }: {
    vault: VaultState
    disabled: boolean
    registrationIncomplete: boolean
    openExistingVault?: Snippet<[savedPasskey?: Snippet]>
    returning?: boolean
    onCreate: () => void
    onExisting: () => void
    onDevicePassphrase: () => void
    restoreDevicePassphraseFocus?: boolean
  } = $props()

  onMount(() => {
    if (restoreDevicePassphraseFocus) void focusAfterRender('device-protection-device-passphrase-choice')
  })
</script>

{#snippet savedPasskey()}
  <WelcomeActionCard
    id="device-protection-use-existing-choice"
    title={vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}
    hint={vault.t(I18N_KEYS.FirstRunExistingPasskeyHint)}
    {disabled}
    onclick={onExisting}
  >
    <KeyRound size={22} />
  </WelcomeActionCard>
{/snippet}

{#if returning}
  {@render openExistingVault?.(savedPasskey)}
{:else}
  <form
    class="grid w-full grid-cols-1 gap-1"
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
      variant="setup"
      class="setup-primary-lead flex w-full items-center justify-center gap-2.5 disabled:opacity-50"
      id="device-protection-setup-btn"
      data-testid="device-protection-setup-btn"
      aria-describedby={registrationIncomplete ? 'passkey-incomplete' : 'passwordless-login-hint'}
      {disabled}
      onclick={() => {
        if (!disabled) onCreate()
      }}
    >
      <Fingerprint size={22} aria-hidden="true" />
      {vault.t(registrationIncomplete ? I18N_KEYS.FirstRunRetryPasskey : I18N_KEYS.FirstRunCreateMyVault)}
    </Button>
    <div class="mt-2 flex items-center" data-testid="welcome-action-bar">
      {#if openExistingVault}
        {@render openExistingVault()}
        <span class="h-5 w-px shrink-0 bg-border" aria-hidden="true"></span>
      {/if}
      <Button
        variant="plain"
        type="button"
        id="device-protection-device-passphrase-choice"
        data-testid="device-protection-device-passphrase-choice"
        class="flex min-h-12 min-w-0 flex-auto items-center justify-center gap-1.5 rounded-[var(--button-radius-compact)] px-1.5 py-2 text-start text-[clamp(0.875rem,3.7vw,0.9375rem)] font-medium leading-tight text-balance hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
        aria-describedby="device-passphrase-choice-hint"
        {disabled}
        onclick={onDevicePassphrase}
      >
        <TextCursorInput size={18} class="shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="min-w-0 [overflow-wrap:anywhere]">{vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseChoice)}</span>
      </Button>
      <span id="device-passphrase-choice-hint" class="sr-only">{vault.t(I18N_KEYS.FirstRunDevicePassphraseTileHint)}</span>
    </div>
    {#if registrationIncomplete}
      {@render savedPasskey()}
    {/if}
  </form>
{/if}
