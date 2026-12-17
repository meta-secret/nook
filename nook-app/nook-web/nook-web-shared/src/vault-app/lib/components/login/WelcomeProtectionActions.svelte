<script lang="ts">
  import { Fingerprint, KeyRound, SlidersHorizontal, TextCursorInput } from '@lucide/svelte'
  import { onMount, untrack, type Snippet } from 'svelte'
  import { focusAfterRender } from './focus-after-render'
  import WelcomeActionCard from './WelcomeActionCard.svelte'
  import WelcomeActionPanel from './WelcomeActionPanel.svelte'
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

  onMount(() => {
    if (restoreWordPinFocus) void focusAfterRender('device-protection-word-pin-choice')
  })
</script>

{#snippet savedPasskey()}
  <WelcomeActionCard
    id="device-protection-use-existing-choice"
    title={vault.t(I18N_KEYS.DeviceProtectionExistingPasskeyAlternativeAction)}
    hint={vault.t(I18N_KEYS.FirstRunExistingPasskeyHint)}
    {disabled}
    onclick={() => {
      optionsOpen = false
      onExisting()
    }}
  >
    <KeyRound size={22} />
  </WelcomeActionCard>
{/snippet}

{#snippet setupOptions()}
  <WelcomeActionPanel
    {vault}
    id="device-protection-options"
    launcher="device-protection-options-toggle"
    label={vault.t(I18N_KEYS.FirstRunMoreSetupOptions)}
    title={vault.t(I18N_KEYS.FirstRunSetUpNewVault)}
    bind:open={optionsOpen}
    {disabled}
  >
    {#snippet icon()}<SlidersHorizontal class="size-5 shrink-0" aria-hidden="true" />{/snippet}
    <div class="grid gap-3">
      {@render savedPasskey()}
      <WelcomeActionCard
        id="device-protection-word-pin-choice"
        title={vault.t(I18N_KEYS.DeviceProtectionWordPinChoice)}
        hint={vault.t(I18N_KEYS.FirstRunWordPinHint)}
        {disabled}
        onclick={onWordPin}
      >
        <TextCursorInput size={22} />
      </WelcomeActionCard>
    </div>
  </WelcomeActionPanel>
{/snippet}

{#if returning}
  {@render openExistingVault?.()}
{:else if optionsOpen}
  {@render setupOptions()}
{:else}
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
      class="flex min-h-14 w-full items-center justify-center gap-2.5 bg-primary px-3 py-3 font-semibold text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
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
    <div class="divider" data-testid="welcome-divider">{vault.t(I18N_KEYS.FirstRunOr)}</div>
    <div class="grid grid-cols-2 gap-3" data-testid="welcome-tiles">
      {@render openExistingVault?.()}
      {@render setupOptions()}
    </div>
    {#if registrationIncomplete}
      {@render savedPasskey()}
    {/if}
  </form>
{/if}

<style>
  .divider {
    display: flex;
    align-items: center;
    gap: 0.875rem;
    margin-block: 0.375rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .divider::before,
  .divider::after {
    content: '';
    flex: 1;
    height: 1px;
    background: linear-gradient(to right, transparent, var(--border));
  }
  .divider::after {
    transform: scaleX(-1);
  }
</style>
