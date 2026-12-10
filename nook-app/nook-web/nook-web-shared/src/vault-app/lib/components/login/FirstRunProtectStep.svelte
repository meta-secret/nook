<!-- Set up or unlock protection before choosing storage. -->
<script lang="ts">
  import { untrack } from 'svelte'
  import SetupProtectionPurpose from './SetupProtectionPurpose.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import DeviceProtectionGate from '$lib/components/DeviceProtectionGate.svelte'
  import { offersFirstRunPasskeyChoices } from '$lib/vault/device-key-unlock'
  import { DeviceProtectionGateFrame } from '$lib/components/device-protection-gate-state'
  import LocalSetupProgress from './LocalSetupProgress.svelte'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { followBrowserExtension } from '$lib/app/extension-setup-offer.svelte'
  import { storageTrackFor } from './local-setup-step'

  let {
    vault,
    onBack,
  }: {
    vault: VaultState
    /** Return to the first screen; nothing was made yet. */
    onBack: () => void
  } = $props()
  const showPasskeyChoices = $derived(
    offersFirstRunPasskeyChoices(vault.deviceProtectionStatus),
  )
  const extension = followBrowserExtension(untrack(() => vault))
</script>

{#snippet context()}
  <div class="setup-dock-context">
    <h2 id="protect-device-heading" tabindex="-1" {@attach focusHeadingOnEntry}>
      {vault.t(I18N_KEYS.FirstRunProtectTitle)}
    </h2>
    <SetupProtectionPurpose {vault} showPasskeyDiagram />
  </div>
{/snippet}

{#snippet back()}
  <SetupDockBack
    label={vault.t(I18N_KEYS.FirstRunBack)}
    testId="first-run-back"
    disabled={vault.isVerifying}
    {onBack}
  />
{/snippet}

<DeviceSetupGuide
  {vault}
  step={1}
  {...vault.firstRunEmptyDriveToken ? { navigation: back } : {}}
>
  {#if !vault.firstRunEmptyDriveToken}<LocalSetupProgress
      {vault}
      navigation={back}
      track={storageTrackFor(extension.browser)}
      current={1}
      pending={vault.isVerifying}
      pendingLabel={showPasskeyChoices
        ? vault.t(I18N_KEYS.DeviceProtectionAuthorizing)
        : ''}
    />{/if}
  <section
    class:setup-dock-row={!showPasskeyChoices}
    class="w-full"
    aria-labelledby="protect-device-heading"
    data-testid="first-run-protect-step"
  >
    {#if !showPasskeyChoices}{@render context()}{/if}
    <div class:setup-dock-controls={!showPasskeyChoices}>
      <DeviceProtectionGate
        {vault}
        frame={DeviceProtectionGateFrame.FirstRun}
        firstRunContext={context}
        creationOnly={false}
        initializeSession={true}
        recoveryAppId={vault.deviceId}
        onBeforeProtectionAction={() => {}}
        onProtectionReady={() => {}}
      />
    </div>
  </section>
</DeviceSetupGuide>
