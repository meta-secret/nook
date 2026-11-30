<!-- Set up or unlock protection before choosing storage. -->
<script lang="ts">
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import DeviceProtectionGate from '$lib/components/DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '$lib/components/device-protection-gate-state'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    onBack,
  }: {
    vault: VaultState
    /** Return to the first screen; nothing was made yet. */
    onBack: () => void
  } = $props()

  const purpose = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.Passkey:
        return vault.t(I18N_KEYS.FirstRunGuideProtectPurpose)
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Pin:
        return vault.t(I18N_KEYS.FirstRunGuideProtectPinPurpose)
      default:
        return ''
    }
  })
</script>

<DeviceSetupGuide {vault} step={1}>
  <section
    class="setup-dock-row"
    aria-labelledby="protect-device-heading"
    data-testid="first-run-protect-step"
  >
    <div class="setup-dock-context">
      <h2 id="protect-device-heading">
        {vault.t(I18N_KEYS.FirstRunProtectTitle)}
      </h2>
      {#if purpose}<p>{purpose}</p>{/if}
    </div>
    <div class="setup-dock-controls">
      <DeviceProtectionGate
        {vault}
        frame={DeviceProtectionGateFrame.Onboarding}
        creationOnly={false}
        initializeSession={true}
        recoveryAppId={vault.deviceId}
        onBeforeProtectionAction={() => {}}
        onProtectionReady={() => {}}
      />
    </div>
    <SetupDockBack
      label={vault.t(I18N_KEYS.FirstRunBack)}
      testId="first-run-back"
      disabled={vault.isVerifying}
      {onBack}
    />
  </section>
</DeviceSetupGuide>
