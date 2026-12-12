<!-- After protection: offer the browser extension where this browser can
install it, then choose where the keyring is kept. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { untrack } from 'svelte'
  import {
    ArrowUpRight,
    ChevronRight,
    Cloud,
    LogIn,
    Puzzle,
    Save,
    ShieldCheck,
    Smartphone,
  } from '@lucide/svelte'
  import FirstRunVaultStep from './FirstRunVaultStep.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    FirstRunExtensionStage,
    FirstRunStage,
  } from '$lib/vault/state/ui.svelte'
  import {
    ExtensionSetupOfferKind,
    extensionSetupBrowser,
  } from '$lib/app/extension-setup'
  import { followBrowserExtension } from '$lib/app/extension-setup-offer.svelte'
  import { ExtensionSetupStatus } from '$lib/extension/install'
  import OptionDivider from '../provider-vaults/OptionDivider.svelte'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { LocalSetupStep } from './local-setup-step'
  import { focusHeadingOnEntry } from './focus-after-render'

  let { vault }: { vault: VaultState } = $props()
  // Keep edits only while choosing storage for this device.
  let draftName = $state(
    untrack(() => vault.t(I18N_KEYS.FirstRunGuidePersonalVault)),
  )
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )
  const extension = followBrowserExtension(untrack(() => vault))
  const step = $derived.by(() => {
    switch (extension.browser.kind) {
      case ExtensionSetupOfferKind.Hidden:
        return LocalSetupStep.Storage
      case ExtensionSetupOfferKind.Visible:
        return vault.firstRunExtension === FirstRunExtensionStage.Offered
          ? LocalSetupStep.Extension
          : LocalSetupStep.StorageAfterExtension
    }
  })
  const installed = $derived(
    extension.browser.kind === ExtensionSetupOfferKind.Visible &&
      extension.browser.setup.status === ExtensionSetupStatus.Installed,
  )
  let installing = $state(false)
  /** What the browser extension does, in the order a user meets it. */
  const extensionBenefits = [
    { key: I18N_KEYS.FirstRunGuideExtensionSignIn, icon: LogIn },
    { key: I18N_KEYS.FirstRunGuideExtensionSave, icon: Save },
    { key: I18N_KEYS.FirstRunGuideExtensionRightSite, icon: ShieldCheck },
  ] as const

  function passExtension(): void {
    vault.firstRunExtension = FirstRunExtensionStage.Passed
  }

  /** The store opens in a new tab while storage is chosen here. */
  async function install(): Promise<void> {
    installing = true
    try {
      await extensionSetupBrowser.openExtensionInstaller()
    } finally {
      installing = false
    }
    passExtension()
  }
</script>

{#snippet extensionChoice()}
  <section
    class="w-full"
    aria-labelledby="first-run-extension-heading"
    data-testid="first-run-extension-step"
  >
    <div class="setup-dock-context">
      <h2
        id="first-run-extension-heading"
        tabindex="-1"
        {@attach focusHeadingOnEntry}
      >
        {vault.t(
          installed
            ? I18N_KEYS.FirstRunExtensionInstalled
            : I18N_KEYS.FirstRunExtensionTitle,
        )}
      </h2>
      <p>{vault.t(I18N_KEYS.FirstRunGuideExtensionBenefit)}</p>
    </div>
    <ul class="extension-benefits" data-testid="first-run-extension-benefits">
      {#each extensionBenefits as benefit (benefit.key)}
        <li>
          <span class="benefit-icon"><benefit.icon size={16} aria-hidden="true" /></span>
          {vault.t(benefit.key)}
        </li>
      {/each}
    </ul>
    <div class="storage-choices">
      {#if installed}
        <Button
          variant="setup"
          id="setup-extension-continue"
          data-testid="setup-extension-continue"
          disabled={busy}
          onclick={passExtension}
        >
          {vault.t(I18N_KEYS.FirstRunIdentityContinue)}
        </Button>
      {:else}
        <Button
          variant="plain"
          id="setup-extension-install"
          data-testid="setup-extension-install"
          class="storage-card lead"
          disabled={busy || installing}
          onclick={() => void install()}
        >
          <span class="storage-icon"><Puzzle size={22} aria-hidden="true" /></span>
          <span class="storage-text">
            <strong>{vault.t(I18N_KEYS.FirstRunGuideExtensionInstall)}</strong>
          </span>
          <ArrowUpRight class="storage-chevron" size={18} aria-hidden="true" />
        </Button>
        <OptionDivider {vault} />
        <Button
          variant="plain"
          id="setup-extension-continue"
          data-testid="setup-extension-continue"
          class="storage-card alt"
          aria-labelledby="setup-extension-skip-title"
          aria-describedby="setup-extension-later"
          disabled={busy || installing}
          onclick={passExtension}
        >
          <span class="storage-text">
            <strong id="setup-extension-skip-title">{vault.t(I18N_KEYS.FirstRunGuideExtensionSkip)}</strong>
            <span id="setup-extension-later">{vault.t(I18N_KEYS.FirstRunGuideExtensionLater)}</span>
          </span>
          <ChevronRight class="storage-chevron" size={16} aria-hidden="true" />
        </Button>
      {/if}
    </div>
  </section>
{/snippet}

{#if vault.firstRun === FirstRunStage.LocalVault}
  <FirstRunVaultStep {vault} bind:draftName />
{:else if step === LocalSetupStep.Extension}
  <LocalSetupStage
    {vault}
    {step}
    focusOnReturn={installed
      ? 'setup-extension-continue'
      : 'setup-extension-install'}
  >
    {@render extensionChoice()}
  </LocalSetupStage>
{:else}
  <LocalSetupStage {vault} {step} focusOnReturn="setup-start-cloud">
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
        <Button
          variant="plain"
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
        </Button>
        <OptionDivider {vault} />
        <Button
          variant="plain"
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
        </Button>
      </div>
    </section>
  </LocalSetupStage>
{/if}

<style>
  .extension-benefits {
    display: grid;
    gap: 0.5rem;
    margin-top: 1rem;
    list-style: none;
  }
  .extension-benefits li {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    color: var(--foreground);
    font-size: 0.875rem;
    line-height: 1.35;
  }
  .benefit-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 1.75rem;
    height: 1.75rem;
    border-radius: var(--radius);
    background: var(--muted);
    color: var(--foreground);
  }
  .storage-choices {
    display: grid;
    width: 100%;
    margin-top: 1.25rem;
    gap: 0.75rem;
  }
  .storage-choices > :global(.storage-card) {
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
  .storage-choices > :global(.storage-card.lead) {
    border-color: color-mix(in oklab, var(--primary) 55%, var(--border));
    background: var(--card);
  }
  .storage-choices > :global(.storage-card:hover:enabled) {
    border-color: var(--muted-foreground);
    background: var(--accent);
  }
  .storage-choices > :global(.storage-card.lead:hover:enabled) {
    border-color: var(--primary);
    background: var(--card);
  }
  .storage-choices > :global(.storage-card:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .storage-choices > :global(.storage-card:disabled) {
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
  .storage-choices > :global(.lead) :global(.storage-icon) {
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
  .storage-choices > :global(.storage-card.alt) {
    gap: 0.75rem;
    padding: 0.625rem 1rem;
  }
  .storage-choices > :global(.alt) :global(.storage-icon) {
    width: 2.25rem;
    height: 2.25rem;
  }
  .storage-choices > :global(.alt) :global(.storage-text) {
    font-size: 0.75rem;
  }
  .storage-choices > :global(.alt) :global(.storage-text strong) {
    font-size: 0.9375rem;
  }
  .storage-choices > :global(.storage-card) :global(.storage-chevron) {
    color: var(--muted-foreground);
    transition: transform 120ms, color 120ms;
  }
  .storage-choices > :global(.storage-card:hover:enabled) :global(.storage-chevron) {
    color: var(--foreground);
    transform: translateX(2px);
  }
</style>
