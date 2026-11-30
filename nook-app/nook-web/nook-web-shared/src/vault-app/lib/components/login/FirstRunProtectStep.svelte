<!-- Set up or unlock protection before choosing storage. -->
<script lang="ts">
  import SetupProtectionPurpose from './SetupProtectionPurpose.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'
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
</script>

<DeviceSetupGuide {vault} step={1}>
  {#snippet navigation()}
    <SetupDockBack
      label={vault.t(I18N_KEYS.FirstRunBack)}
      testId="first-run-back"
      disabled={vault.isVerifying}
      {onBack}
    />
  {/snippet}
  <section
    class="setup-dock-row"
    aria-labelledby="protect-device-heading"
    data-testid="first-run-protect-step"
  >
    <div class="setup-dock-context">
      <h2
        id="protect-device-heading"
        tabindex="-1"
        {@attach focusHeadingOnEntry}
      >
        {vault.t(I18N_KEYS.FirstRunProtectTitle)}
      </h2>
      <SetupProtectionPurpose {vault} showPasskeyDiagram />
    </div>
    <div class="setup-dock-controls">
      <DeviceProtectionGate
        {vault}
        frame={DeviceProtectionGateFrame.FirstRun}
        creationOnly={false}
        initializeSession={true}
        recoveryAppId={vault.deviceId}
        onBeforeProtectionAction={() => {}}
        onProtectionReady={() => {}}
      />
    </div>
  </section>
</DeviceSetupGuide>
