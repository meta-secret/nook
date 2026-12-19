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
  import WelcomePrinciples from './WelcomePrinciples.svelte'
  import { PrincipleAccess } from './welcome-principles'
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
  // The first principle names the unlock method only once it is known.
  const access = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Passkey:
        return PrincipleAccess.Passkey
      case DeviceProtectionStatus.DevicePassphrase:
        return PrincipleAccess.DevicePassphrase
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Unlocked:
      case DeviceProtectionStatus.Error:
        return PrincipleAccess.Undetermined
    }
  })

  // Keyboard and screen-reader users land on the action, but pointer and
  // touch users should not see a keyboard ring before they interact.
  function focusUnlock(button: HTMLButtonElement): void {
    const focusOptions: FocusOptions = { focusVisible: false }
    void tick().then(() => {
      if (
        button.isConnected &&
        !button.disabled &&
        document.activeElement === document.body
      )
        button.focus(focusOptions)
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
  <div class="welcome-title-row">
    <h1 id="setup-locked-heading" class="welcome-title">
      {vault.t(I18N_KEYS.FirstRunTitle)}
    </h1>
    {#if !header?.compact}
      <div class="welcome-title-tools">
        <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />
      </div>
    {/if}
  </div>
  <figure
    data-testid="setup-unlock-diagram"
    aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}
  >
    <DeviceLocations {vault} welcome staticDevices />
    <div class="setup-divider" aria-hidden="true"></div>
  </figure>
  <WelcomePrinciples {vault} {access} />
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
        class="setup-primary-lead"
        id="setup-unlock-device"
        data-testid="setup-unlock-device"
        disabled={busy || isInitializing}
        {@attach !busy && !isInitializing ? focusUnlock : () => {}}
        aria-live="polite"
        onclick={unlock}
      >
        {#if busy}<RefreshCw
            class="size-4 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />
        {:else if vault.deviceProtectionStatus === DeviceProtectionStatus.Passkey}
          <Fingerprint size={22} aria-hidden="true" />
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
  /* The welcome page's title, diagram and principles explain what unlocking
     opens; the principles add their own gap under the divider. */
  h1 {
    color: var(--setup-ink);
    text-align: center;
  }
  figure {
    margin-bottom: 0.75rem;
    --setup-signal: var(--setup-dim);
    --column: 1;
  }
  /* This device is the subject; the places it syncs with recede. */
  figure :global(.source :is(.symbol, .location-label)) {
    color: var(--setup-ink);
  }
  figure :global(.source .location-label) {
    font-weight: 600;
  }
  figure :global(:is(.cloud, .destination) :is(.symbol, .location-label)) {
    color: var(--setup-dim);
  }
  figure :global(:is(.cloud, .destination) .symbol),
  figure :global(.connector) {
    opacity: 0.45;
  }
  p {
    font-size: 0.9375rem;
    color: var(--setup-quiet);
    line-height: 1.45;
  }
  @media (width < 40rem) {
    .locked {
      width: min(100%, 26rem);
      /* Give the docked action's auto margin the available height even when
         switching from the content-sized desktop gate. */
      min-block-size: calc(100dvh - var(--app-header-height) - env(safe-area-inset-bottom));
      --dot-pitch: clamp(2.6px, 1vw - 0.6px, 3.8px);
    }
  }
  /* The action docks in the thumb zone below the principles. */
  .controls {
    margin-top: auto;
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
</style>
