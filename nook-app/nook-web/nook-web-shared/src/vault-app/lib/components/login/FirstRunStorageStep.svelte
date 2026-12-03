<script lang="ts">
  import { untrack } from 'svelte'
  import FirstRunVaultStep from './FirstRunVaultStep.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'
  import OptionDivider from '../provider-vaults/OptionDivider.svelte'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'

  let { vault }: { vault: VaultState } = $props()
  // Keep edits only while choosing storage for this device.
  let draftName = $state(
    untrack(() => vault.t(I18N_KEYS.FirstRunGuidePersonalVault)),
  )
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )
</script>

{#if vault.firstRun === FirstRunStage.LocalVault}
  <FirstRunVaultStep {vault} bind:draftName />
{:else}
  <LocalSetupStage
    {vault}
    current={2}
    choosingStorage
    focusOnReturn="setup-start-cloud"
  >
    <section
      class="setup-dock-row"
      aria-labelledby="choose-storage-heading"
      data-testid="first-run-storage-step"
    >
      <div class="setup-dock-context">
        <h2
          id="choose-storage-heading"
          tabindex="-1"
          {@attach focusHeadingOnEntry}
        >
          {vault.t(I18N_KEYS.FirstRunStorageTitle)}
        </h2>
      </div>
      <div class="setup-dock-controls">
        <button
          type="button"
          id="setup-start-cloud"
          data-testid="setup-start-cloud"
          class="device-setup-primary"
          aria-describedby="setup-cloud-benefit"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.Discover)}
          >{vault.t(I18N_KEYS.FirstRunGuideConnectCloud)}</button
        >
        <p id="setup-cloud-benefit">
          {vault.t(I18N_KEYS.FirstRunGuideDiscoverBenefit)}
        </p>
        <OptionDivider {vault} />
        <button
          type="button"
          class="device-setup-secondary local-only"
          data-testid="setup-open-vault"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.LocalVault)}
          >{vault.t(I18N_KEYS.FirstRunGuideUseLocal)}</button
        >
      </div>
    </section>
  </LocalSetupStage>
{/if}

<style>
  #setup-cloud-benefit {
    color: var(--setup-quiet);
    font-size: 0.875rem;
    line-height: 1.45;
  }
  .device-setup-secondary.local-only {
    width: 100%;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--setup-dim);
    text-decoration: none;
  }
  .local-only:hover {
    border-color: var(--setup-ink);
  }
</style>
