<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
  import { onMount, tick } from 'svelte'
  import { Fingerprint, RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceLocations from './DeviceLocations.svelte'
  import './device-setup-layout.css'

  const header = WelcomeHeader.current()

  let {
    vault,
    isVerifying,
    isInitializing,
    discovering = false,
    onRetry,
    onUnlock,
    onVisibility,
  }: {
    vault: VaultState
    isVerifying: boolean
    isInitializing: boolean
    discovering?: boolean
    onRetry?: () => Promise<void>
    onUnlock: () => Promise<void>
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
</script>

<section
  class="locked device-setup-layout setup-page"
  {@attach header?.attach}
  data-testid="setup-locked-device"
  aria-labelledby="setup-locked-heading"
>
  {#if !header?.compact}
    <div class="mb-2"><KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} /></div>
  {/if}
  <figure
    data-testid="setup-unlock-diagram"
    aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}
  >
    <DeviceLocations {vault} welcome staticDevices />
  </figure>
  <header>
    <h1 id="setup-locked-heading">
      {vault.t(I18N_KEYS.FirstRunUnlockDevice)}
    </h1>
    {#if !discovering && !onRetry && !vault.deviceProtectionReady}
      <p id="setup-unlock-method">
        {vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.WordPin
          ? I18N_KEYS.DeviceProtectionWordPinTitle
          : I18N_KEYS.FirstRunUnlockDevicePasskey)}
      </p>
    {/if}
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
          />
        {:else if vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey}
          <Fingerprint size={21} aria-hidden="true" />
        {/if}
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
    display: flex;
    flex-direction: column;
    overflow-wrap: anywhere;
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-bottom: 1.5rem;
  }
  figure {
    margin-bottom: clamp(2rem, 7vh, 4rem);
    --setup-signal: var(--setup-dim);
    --column: 1;
  }
  figure :global(.source .symbol),
  figure :global(.source .location-label) {
    color: var(--foreground);
  }
  figure :global(.cloud .symbol),
  figure :global(.destination .symbol) {
    color: var(--setup-dim);
  }
  figure :global(.connector) {
    opacity: 0.35;
  }
  header {
    margin-top: auto;
  }
  h1 {
    color: var(--setup-ink);
    font-size: clamp(1.6rem, 4vw, 2.25rem);
    letter-spacing: -0.025em;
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
  @media (width < 40rem) {
    .locked {
      width: min(100%, 26rem);
      --dot-pitch: clamp(2.6px, 1vw - 0.6px, 3.8px);
    }
  }
  .controls {
    padding-top: 1.25rem;
    display: grid;
    gap: 0.75rem;
  }
  .controls > :global(button) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    justify-self: start;
    width: 100%;
    min-height: 3.5rem;
    white-space: normal;
  }
  .controls > :global(button:disabled) {
    opacity: 0.6;
  }
  .failure {
    color: var(--destructive);
    overflow-wrap: anywhere;
  }
  .locked .controls > :global(button.device-setup-primary) {
    background: var(--foreground);
    color: var(--background);
    border: 0;
    outline: none;
    box-shadow: none;
  }
  .locked .controls > :global(button.device-setup-primary:enabled:hover:not(:focus-visible)) {
    background: color-mix(in srgb, var(--foreground) 92%, var(--background));
  }
  .locked .controls > :global(button.device-setup-primary:focus-visible) {
    outline: 2px solid var(--foreground);
    outline-offset: 3px;
  }
  @media (forced-colors: active) {
    .locked .controls > :global(button.device-setup-primary:focus-visible) {
      outline: 2px solid Highlight;
      outline-offset: 2px;
    }
  }
</style>
