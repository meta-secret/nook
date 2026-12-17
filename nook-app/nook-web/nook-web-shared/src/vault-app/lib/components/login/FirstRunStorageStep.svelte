<!-- After protection: offer the browser extension where this browser can
install it, then choose where the keyring is kept. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { untrack } from 'svelte'
  import {
    ArrowUpRight,
    ChevronRight,
    Cloud,
    Clock,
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
          class="storage-card"
          disabled={busy || installing}
          onclick={() => void install()}
        >
          <span class="storage-icon"><Puzzle size={22} aria-hidden="true" /></span>
          <span class="storage-text">
            <strong>{vault.t(I18N_KEYS.FirstRunGuideExtensionInstall)}</strong>
          </span>
          <ArrowUpRight class="storage-chevron" size={18} aria-hidden="true" />
        </Button>
        <Button
          variant="plain"
          id="setup-extension-continue"
          data-testid="setup-extension-continue"
          class="storage-card"
          aria-labelledby="setup-extension-skip-title"
          aria-describedby="setup-extension-later"
          disabled={busy || installing}
          onclick={passExtension}
        >
          <span class="storage-icon"><Clock size={22} aria-hidden="true" /></span>
          <span class="storage-text">
            <strong id="setup-extension-skip-title">{vault.t(I18N_KEYS.FirstRunGuideExtensionSkip)}</strong>
            <span id="setup-extension-later">{vault.t(I18N_KEYS.FirstRunGuideExtensionLater)}</span>
          </span>
          <ChevronRight class="storage-chevron" size={18} aria-hidden="true" />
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
      class="sync-decision w-full text-start"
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
        <p id="setup-cloud-benefit">{vault.t(I18N_KEYS.FirstRunGuideDiscoverBenefit)}</p>
      </div>
      <div class="sync-actions grid w-full pt-5">
        <Button
          variant="setup"
          id="setup-start-cloud"
          data-testid="setup-start-cloud"
          class="setup-primary-lead flex w-full items-center justify-center gap-2.5 disabled:opacity-50"
          aria-describedby="setup-cloud-benefit"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.Discover)}
        >
          <Cloud size={22} aria-hidden="true" />
          <span id="setup-cloud-title">{vault.t(I18N_KEYS.FirstRunGuideConnectCloud)}</span>
        </Button>
        <Button
          variant="plain"
          class="mt-3 flex min-h-12 w-full items-center justify-center gap-2.5 rounded-[var(--button-radius-compact)] px-2 py-2 text-start hover:bg-accent disabled:opacity-50"
          id="setup-open-vault"
          data-testid="setup-open-vault"
          aria-labelledby="setup-local-title"
          aria-describedby="setup-local-benefit"
          disabled={busy}
          onclick={() => (vault.firstRun = FirstRunStage.LocalVault)}
        >
          <Smartphone class="shrink-0 text-muted-foreground" size={20} aria-hidden="true" />
          <span class="grid min-w-0 gap-0.5 text-pretty">
            <span id="setup-local-title" class="font-medium">{vault.t(I18N_KEYS.FirstRunGuideUseLocal)}</span>
            <span id="setup-local-benefit" class="text-sm leading-5 text-muted-foreground">
              {vault.t(I18N_KEYS.FirstRunGuideCreateOffline)}
            </span>
          </span>
        </Button>
      </div>
    </section>
  </LocalSetupStage>
{/if}

<style>
  #choose-storage-heading {
    font-size: clamp(1.625rem, 7vw, 2rem);
    line-height: 1.15;
    text-wrap: balance;
  }
  #setup-cloud-benefit {
    margin-top: 0.625rem;
    max-width: 46ch;
    font-size: 1rem;
    text-wrap: pretty;
  }
  @media (width < 40rem) {
    .sync-decision {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
    }
    .sync-actions {
      margin-top: auto;
    }
  }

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
  .benefit-icon,
  .storage-icon {
    flex: none;
    color: var(--muted-foreground);
  }
  .storage-choices {
    display: grid;
    width: 100%;
    margin-top: 1rem;
    gap: 0.75rem;
  }
  .storage-choices > :global(.storage-card) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    min-height: 4rem;
    padding: 1rem;
    border-radius: var(--button-radius-compact);
    background: var(--recess);
    color: var(--foreground);
    text-align: start;
  }
  .storage-choices > :global(.storage-card:hover:enabled) {
    background: var(--accent);
  }
  .storage-choices > :global(.storage-card:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .storage-choices > :global(.storage-card:disabled) {
    opacity: 0.55;
  }
  .storage-icon {
    align-self: start;
  }
  .storage-text {
    display: grid;
    gap: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .storage-text strong {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .storage-choices :global(.storage-chevron) {
    color: var(--muted-foreground);
  }
</style>
