<!--
What connects to what: the passkey opens this extension now;
the identity and its vaults connect to it next. The Nook tab and the side
panel lead their key ceremonies with it.
-->
<script lang="ts">
  import { Fingerprint, FolderKey, Puzzle } from '@lucide/svelte'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import { type ExtensionI18n, extensionLocaleCatalog } from '../lib/i18n'
  import type { DeviceProtectionStatus } from '../lib/nook-wasm'
  import {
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
  /** First use: the key is being set up; the identity connects next. */
  const phase = $derived(DeviceProtectionStageMap.phase(stage))
</script>

<div
  class="connect-chain"
  role="img"
  aria-label={translatePlain(I18N_KEYS.ExtensionDeviceSetupChainPasskey)}
  data-testid="device-setup-chain"
  data-key="passkey"
>
  <div class="chain-node is-on" aria-hidden="true">
    <span class="chain-icon">
      <Fingerprint size={18} />
    </span>
    <span class="chain-label">
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupNodePasskey)}
    </span>
  </div>
  <span class="chain-link is-on" aria-hidden="true"></span>
  <div class="chain-node is-on" aria-hidden="true">
    <span class="chain-icon"><Puzzle size={18} /></span>
    <span class="chain-label">
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupNodeExtension)}
    </span>
  </div>
  <span class="chain-link" aria-hidden="true"></span>
  <div class="chain-node" aria-hidden="true">
    <span class="chain-icon"><FolderKey size={18} /></span>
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
