<script lang="ts">
  import { untrack } from 'svelte'
  import { ChevronRight, Cloud, Smartphone } from '@lucide/svelte'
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
      class="w-full"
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
      <div class="storage-choices">
        <button
          type="button"
          id="setup-start-cloud"
          data-testid="setup-start-cloud"
          class="storage-card lead"
          aria-labelledby="setup-cloud-title"
          aria-describedby="setup-cloud-benefit"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.Discover)}
        >
          <span class="storage-icon"><Cloud size={22} aria-hidden="true" /></span>
          <span class="storage-text">
            <strong id="setup-cloud-title">{vault.t(I18N_KEYS.FirstRunGuideConnectCloud)}</strong>
            <span id="setup-cloud-benefit">{vault.t(I18N_KEYS.FirstRunGuideDiscoverBenefit)}</span>
          </span>
          <ChevronRight class="storage-chevron" size={18} aria-hidden="true" />
        </button>
        <OptionDivider {vault} />
        <button
          type="button"
          class="storage-card alt"
          data-testid="setup-open-vault"
          aria-labelledby="setup-local-title"
          aria-describedby="setup-local-benefit"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.LocalVault)}
        >
          <span class="storage-icon"><Smartphone size={18} aria-hidden="true" /></span>
          <span class="storage-text">
            <strong id="setup-local-title">{vault.t(I18N_KEYS.FirstRunGuideUseLocal)}</strong>
            <span id="setup-local-benefit">{vault.t(I18N_KEYS.FirstRunGuideCreateOffline)}</span>
          </span>
          <ChevronRight class="storage-chevron" size={16} aria-hidden="true" />
        </button>
      </div>
    </section>
  </LocalSetupStage>
{/if}

<style>
  .storage-choices {
    display: grid;
    width: 100%;
    margin-top: 1.25rem;
    gap: 0.75rem;
  }
  .storage-card {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.875rem;
    width: 100%;
    padding: 1rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: transparent;
    color: var(--foreground);
    text-align: start;
    transition: border-color 120ms, background-color 120ms;
  }
  .storage-card.lead {
    border-color: color-mix(in oklab, var(--primary) 55%, var(--border));
    background: var(--card);
  }
  .storage-card:hover:enabled {
    border-color: var(--muted-foreground);
    background: var(--accent);
  }
  .storage-card.lead:hover:enabled {
    border-color: var(--primary);
    background: var(--card);
  }
  .storage-card:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .storage-card:disabled {
    opacity: 0.55;
  }
  .storage-icon {
    display: grid;
    place-items: center;
    width: 2.75rem;
    height: 2.75rem;
    border-radius: var(--radius);
    background: var(--muted);
    color: var(--foreground);
  }
  .lead .storage-icon {
    background: var(--primary);
    color: var(--primary-foreground);
  }
  .storage-text {
    display: grid;
    gap: 0.2rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .storage-text strong {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .storage-card.alt {
    gap: 0.75rem;
    padding: 0.625rem 1rem;
  }
  .alt .storage-icon {
    width: 2.25rem;
    height: 2.25rem;
  }
  .alt .storage-text {
    font-size: 0.75rem;
  }
  .alt .storage-text strong {
    font-size: 0.9375rem;
  }
  .storage-card :global(.storage-chevron) {
    color: var(--muted-foreground);
    transition: transform 120ms, color 120ms;
  }
  .storage-card:hover:enabled :global(.storage-chevron) {
    color: var(--foreground);
    transform: translateX(2px);
  }
</style>
