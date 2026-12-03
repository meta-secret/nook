<script lang="ts">
  import { ArrowRight, Fingerprint, Vault } from '@lucide/svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    showPasskeyDiagram = false,
  }: { vault: VaultState; showPasskeyDiagram?: boolean } = $props()

  const purpose = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.Passkey:
        return I18N_KEYS.FirstRunGuideProtectPurpose
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Pin:
        return I18N_KEYS.FirstRunGuideProtectPinPurpose
      case DeviceProtectionStatus.Error:
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Unlocked:
        return ''
    }
  })
</script>

{#if showPasskeyDiagram && purpose === I18N_KEYS.FirstRunGuideProtectPurpose}
  <div class="passkey-diagram" role="img" aria-label={vault.t(purpose)}>
    <span class="node">
      <Fingerprint size={22} strokeWidth={1.6} aria-hidden="true" />
      {vault.t(I18N_KEYS.FirstRunDiagramPasskey)}
    </span>
    <ArrowRight size={16} strokeWidth={1.6} aria-hidden="true" />
    <span class="node">
      <Vault size={22} strokeWidth={1.6} aria-hidden="true" />
      {vault.t(I18N_KEYS.FirstRunLocalFirstVault)}
    </span>
  </div>
{:else if purpose}
  <p>{vault.t(purpose)}</p>
{/if}

<style>
  .passkey-diagram {
    display: inline-grid;
    grid-template-columns: auto 1rem auto;
    align-items: start;
    column-gap: 0.625rem;
    max-width: 100%;
    margin-top: 0.75rem;
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    line-height: 1.35;
    text-align: center;
  }
  .node {
    display: grid;
    justify-items: center;
    gap: 0.3rem;
  }
  .node :global(svg) {
    color: var(--setup-ink);
  }
  .passkey-diagram > :global(svg) {
    margin-top: 3px;
  }
</style>
