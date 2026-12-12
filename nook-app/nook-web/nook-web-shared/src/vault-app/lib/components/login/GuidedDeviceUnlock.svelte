<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
  import { onMount, tick } from 'svelte'
  import { RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import CardPinUnlock from '$lib/components/identities/CardPinUnlock.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import { focusAfterRender } from './focus-after-render'
  import './device-setup-layout.css'

  let {
    vault,
    isVerifying,
    isInitializing,
    discovering = false,
    onRetry,
    pinProtected,
    pinOpen,
    onUnlock,
    onUnlockPin,
    onCancelPin,
    onVisibility,
  }: {
    vault: VaultState
    isVerifying: boolean
    isInitializing: boolean
    discovering?: boolean
    onRetry?: () => Promise<void>
    pinProtected: boolean
    pinOpen: boolean
    onUnlock: () => Promise<void>
    onUnlockPin: (pin: string) => Promise<void>
    onCancelPin: () => void
    onVisibility?: (visible: boolean) => void
  } = $props()

  let pending = $state(false)
  let attempted = $state(false)
  const busy = $derived(isVerifying || pending)

  function focusUnlock(button: HTMLButtonElement): void {
    void tick().then(() => {
      if (
        button.isConnected &&
        !button.disabled &&
        document.activeElement === document.body
      )
        button.focus()
    })
  }
  onMount(() => {
    onVisibility?.(true)
    return () => onVisibility?.(false)
  })
  async function unlock(): Promise<void> {
    if (busy || isInitializing) return
    attempted = true
    vault.dismissError()
    pending = true
    try {
      await onUnlock()
    } finally {
      pending = false
    }
    if (pinOpen) await focusAfterRender('card-pin-input')
  }
  async function retry(): Promise<void> {
    if (!onRetry || pending) return
    pending = true
    try {
      await onRetry()
    } finally {
      pending = false
    }
  }
  async function cancelPin(): Promise<void> {
    attempted = false
    vault.dismissError()
    onCancelPin()
    await focusAfterRender('setup-unlock-device')
  }
</script>

<section
  class="locked device-setup-layout"
  data-testid="setup-locked-device"
  aria-labelledby="setup-locked-heading"
>
  <div class="mb-2"><KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} /></div>
  <header>
    <VaultPictogram kind={PictogramKind.Device} />
    <div>
      <h1 id="setup-locked-heading">
        {vault.t(I18N_KEYS.FirstRunUnlockDevice)}
      </h1>
      {#if !discovering && !onRetry && !vault.deviceProtectionReady}
        <p id="setup-unlock-method">
          {vault.t(
            pinProtected
              ? I18N_KEYS.FirstRunUnlockDevicePin
              : I18N_KEYS.FirstRunUnlockDevicePasskey,
          )}
        </p>
      {/if}
    </div>
  </header>
  <div class="controls">
    {#if vault.sessionExpiredByIdle}
      <p role="status" data-testid="login-session-expired">
        {vault.t(I18N_KEYS.SessionExpiredIdle)}
      </p>
    {/if}
    {#if discovering || (onRetry && pending)}
      <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
    {:else if onRetry}
      <p role="alert">
        {vault.t(I18N_KEYS.FirstRunUnlockDeviceReadFailed)}
      </p>
      <Button
        variant="setup"
        {@attach focusUnlock}
        onclick={retry}>{vault.t(I18N_KEYS.FirstRunConnectRetry)}</Button
      >
    {:else if pinOpen}
      <CardPinUnlock
        {vault}
        guided
        {isVerifying}
        onUnlock={onUnlockPin}
        onCancel={cancelPin}
      />
    {:else}
      <Button
        variant="setup"
        id="setup-unlock-device"
        data-testid="setup-unlock-device"
        disabled={busy || isInitializing}
        {...vault.deviceProtectionReady
          ? {}
          : { 'aria-describedby': 'setup-unlock-method' }}
        {@attach !busy && !isInitializing ? focusUnlock : () => {}}
        aria-live="polite"
        onclick={unlock}
      >
        {#if busy}<RefreshCw
            class="size-4 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />{/if}
        {vault.t(busy ? I18N_KEYS.LoginUnlocking : I18N_KEYS.LoginUnlockBtn)}
      </Button>
      {#if attempted && !busy && vault.errorMsg}
        <p role="alert" class="failure" data-testid="setup-unlock-error">
          {vault.errorMsg}
        </p>
      {/if}
    {/if}
  </div>
</section>

<style>
  .locked {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-block: clamp(1.5rem, 5vw, 3.5rem) 0.5rem;
  }
  header {
    display: flex;
    align-items: center;
    gap: clamp(1rem, 3vw, 1.5rem);
  }
  header :global(svg) {
    flex: none;
    color: var(--setup-quiet);
  }
  h1 {
    color: var(--setup-ink);
    font-size: clamp(1.6rem, 4vw, 2.25rem);
    letter-spacing: -0.045em;
    line-height: 1.15;
  }
  p {
    font-size: 0.9375rem;
    color: var(--setup-quiet);
    line-height: 1.45;
  }
  header p {
    margin-top: 0.375rem;
  }
  .controls {
    margin-top: 1.5rem;
    padding-top: 1.25rem;
    border-top: 1px solid var(--setup-rule);
    display: grid;
    gap: 0.75rem;
  }
  .controls > :global(button) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    justify-self: start;
    min-width: 8rem;
  }
  .controls > :global(button:disabled) {
    opacity: 0.6;
  }
  .failure {
    color: var(--destructive);
    overflow-wrap: anywhere;
  }
  @media (max-width: 540px) {
    .controls > :global(button) {
      width: 100%;
    }
  }
</style>
