<!--
What connects to what: the key (passkey or PIN) opens this extension now;
the identity and its vaults connect to it next. The Nook tab and the side
panel lead their key ceremonies with it.
-->
<script lang="ts">
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import { type ExtensionI18n, extensionLocaleCatalog } from '../lib/i18n'
  import type { DeviceProtectionStatus } from '../lib/nook-wasm'
  import {
    DeviceProtectionKeyKind,
    DeviceProtectionPhase,
    DeviceProtectionStageMap,
  } from './device-protection-ceremony'

  type ConnectChainProps = {
    readonly i18n: ExtensionI18n
    /** The status the ceremony beside the chain sets up or unlocks. */
    readonly status: DeviceProtectionStatus
  }

  let { i18n, status }: ConnectChainProps = $props()

  function translatePlain(key: I18nKey): string {
    return i18n.t(extensionLocaleCatalog.plainExtensionTranslation(key))
  }

  const stage = $derived(DeviceProtectionStageMap.from(status))
  /** The extension's key is a PIN rather than a passkey. */
  const keyKind = $derived(DeviceProtectionStageMap.keyKind(stage))
  /** First use: the key is being set up; the identity connects next. */
  const phase = $derived(DeviceProtectionStageMap.phase(stage))

  /** The chain's accessible summary for the key being set up or used. */
  function summaryKey(): I18nKey {
    switch (keyKind) {
      case DeviceProtectionKeyKind.Pin:
        return I18N_KEYS.ExtensionDeviceSetupChainPin
      case DeviceProtectionKeyKind.Passkey:
        return I18N_KEYS.ExtensionDeviceSetupChainPasskey
    }
  }

  function keyLabel(): I18nKey {
    switch (keyKind) {
      case DeviceProtectionKeyKind.Pin:
        return I18N_KEYS.ExtensionDeviceSetupNodePin
      case DeviceProtectionKeyKind.Passkey:
        return I18N_KEYS.ExtensionDeviceSetupNodePasskey
    }
  }
</script>

<div
  class="connect-chain"
  role="img"
  aria-label={translatePlain(summaryKey())}
  data-testid="device-setup-chain"
  data-key={keyKind}
>
  <div class="chain-node chain-key is-on" aria-hidden="true">
    <span class="chain-icon">
      <svg viewBox="0 0 48 42" aria-hidden="true" fill="none">
        {#if keyKind === DeviceProtectionKeyKind.Pin}
          <g transform="rotate(-8 24 21)">
            <rect
              x="12"
              y="3"
              width="24"
              height="35"
              rx="6"
              fill="currentColor"
            />
            <rect
              x="16"
              y="8"
              width="16"
              height="7"
              rx="2"
              fill="var(--chain-surface)"
            />
            <g fill="var(--chain-detail)">
              <circle cx="18" cy="22" r="1.8" />
              <circle cx="24" cy="22" r="1.8" />
              <circle cx="30" cy="22" r="1.8" />
              <circle cx="18" cy="29" r="1.8" />
              <circle cx="24" cy="29" r="1.8" />
              <circle cx="30" cy="29" r="1.8" />
            </g>
          </g>
        {:else}
          <g transform="rotate(-24 24 21)">
            <rect
              x="18"
              y="2"
              width="13"
              height="12"
              rx="2"
              fill="var(--chain-surface)"
            />
            <path d="M21 6h2v3h-2zm5 0h2v3h-2z" fill="var(--chain-detail)" />
            <rect
              x="12"
              y="10"
              width="25"
              height="29"
              rx="8"
              fill="currentColor"
            />
            <path
              d="M18 24a6.5 6.5 0 0 1 13 0m-10 5c1-1.6 1-3.2 1-5a2.5 2.5 0 0 1 5 0c0 3-.6 5.4-2 7.5m-1-6.8c0 2.9-.5 4.4-1.4 5.9m6.6-5.5c-.1 2.6-.6 4.5-1.5 6"
              stroke="var(--chain-detail)"
              stroke-width="1.4"
              stroke-linecap="round"
            />
          </g>
        {/if}
      </svg>
    </span>
    <span class="chain-label">
      {translatePlain(keyLabel())}
    </span>
  </div>
  <svg class="chain-link" viewBox="0 0 7 10" aria-hidden="true">
    <path d="m1 1 5 4-5 4z" fill="currentColor" />
  </svg>
  <div class="chain-node chain-extension is-on" aria-hidden="true">
    <span class="chain-icon">
      <svg viewBox="0 0 48 42" aria-hidden="true">
        <rect x="3" y="7" width="38" height="27" rx="5" fill="currentColor" />
        <rect
          x="6"
          y="14"
          width="32"
          height="17"
          rx="2"
          fill="var(--chain-surface)"
        />
        <rect
          x="9"
          y="10"
          width="17"
          height="1.6"
          rx=".8"
          fill="var(--chain-detail)"
        />
        <path
          d="M29 22h3a3 3 0 1 1 6 0h3v4a2.8 2.8 0 1 1 0 5.6V35a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-3a2.7 2.7 0 0 0 0-5.4v-3.1a1.5 1.5 0 0 1 1-1.5Z"
          fill="var(--chain-detail)"
        />
      </svg>
    </span>
    <span class="chain-label">
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupNodeExtension)}
    </span>
  </div>
  <svg class="chain-link" viewBox="0 0 7 10" aria-hidden="true">
    <path d="m1 1 5 4-5 4z" fill="currentColor" />
  </svg>
  <div class="chain-node chain-identity" aria-hidden="true">
    <span class="chain-icon">
      <svg viewBox="0 0 48 42" aria-hidden="true">
        <path
          d="M5 13a4 4 0 0 1 4-4h10l3 4h13a4 4 0 0 1 4 4v13H5Z"
          fill="var(--chain-surface)"
        />
        <path
          d="M5 17h36a2 2 0 0 1 2 2.4l-2.4 12a4 4 0 0 1-4 3.2H10a4 4 0 0 1-4-3.5Z"
          fill="currentColor"
        />
        <path
          d="M27 23a3.2 3.2 0 1 0-4.6 2.8l-.6 3.3h4.1l-.6-3.3A3.2 3.2 0 0 0 27 23Z"
          fill="var(--chain-detail)"
        />
      </svg>
    </span>
    <span class="chain-label">
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupNodeIdentity)}
    </span>
    {#if phase === DeviceProtectionPhase.Setup}
      <span class="chain-tag">
        {translatePlain(I18N_KEYS.ExtensionDeviceSetupNodeNext)}
      </span>
    {/if}
  </div>
</div>
