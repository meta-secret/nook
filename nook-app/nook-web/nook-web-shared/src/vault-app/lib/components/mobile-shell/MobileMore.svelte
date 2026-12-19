<script lang="ts">
  import { ChevronRight, CircleHelp, ExternalLink, Fingerprint, Globe, Moon, ScrollText, Sun, Tag, Vault } from '@lucide/svelte'
  import type { NookAppLocale } from '$app-wasm'
  import { I18N_KEYS as K } from '../../../../generated/i18n-keys'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { ColorMode } from '$lib/app/theme'
  import { LOGS_PATH } from '$lib/content/legal'
  import { ApplicationPath } from '$lib/runtime/routes'
  import type { VaultState } from '$lib/vault.svelte'
  import { ActiveVaultKind } from '$lib/vault/state/provider.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { Button } from '$lib/components/ui/button'
  import BrowserDataCleanup from '../settings/BrowserDataCleanup.svelte'
  import HeaderLanguageSelect from '../HeaderLanguageSelect.svelte'
  import SimpleReleasesPage from '../app/SimpleReleasesPage.svelte'
  import SiteFooter from '../SiteFooter.svelte'
  import VaultAdminVaults from '../VaultAdminVaults.svelte'
  import { MobileLocalPage, MobilePage, MobileSheet, type MobilePlace, type MobileShell } from './mobile-shell.svelte'
  import { MobileShellPresence } from './mobile-shell-presence.svelte'

  let { vault, shell, place }: {
    vault: VaultState
    shell: MobileShell
    place: MobilePlace
  } = $props()

  const presence = MobileShellPresence.current()
  const dark = $derived(presence && presence.theme.colorMode() === ColorMode.Dark)
  const snapshot = $derived(vault.keyringControl.snapshot)
  const releases = simpleReleaseArchive.supported && !ApplicationPath.current.releaseMount

  async function selectLanguage(newLocale: NookAppLocale): Promise<boolean> {
    const request: Parameters<typeof vault.updateLocale>[0] = { newLocale }
    const result = await vault.updateLocale(request)
    if (result.isOk()) return true
    vault.errorMsg = vault.t(result.error.translationKey)
    return false
  }

  function manageVaults(): void {
    new VaultWorkspaceActions(vault).openSection(WorkspaceSection.Vaults)
  }
</script>

<div class="min-w-0 px-4 pt-4 pb-6" data-testid="mobile-more">
  {#if place.page === MobilePage.Vaults}
    <VaultAdminVaults
      {vault}
      isVerifying={vault.isVerifying}
      isInitializing={vault.isInitializing}
      onRequestNewVault={() => shell.show(MobileSheet.NewVault)}
      onCreateVault={(label: string) => vault.createLocalVaultWithDeviceKeys(label)}
    />
  {:else if place.page === MobilePage.Versions && releases}
    <SimpleReleasesPage panel={{ locale: vault.locale, close: () => shell.back(), shellBack: true }} />
  {:else if place.page === MobilePage.Advanced}
    <p class="mb-5 text-sm text-pretty text-muted-foreground">
      {vault.t(K.WorkspaceMobileKeyringExplanation)}
    </p>
    <dl class="grid gap-5" data-testid="mobile-identifiers">
      {#if snapshot}
        <div>
          <dt class="text-sm text-muted-foreground">{vault.t(K.WorkspaceMobileKeyringId)}</dt>
          <dd class="mt-1 select-text font-mono text-sm [overflow-wrap:anywhere]">{snapshot.keyringId}</dd>
        </div>
      {/if}
      {#if vault.activeVault.kind === ActiveVaultKind.Open}
        <div>
          <dt class="text-sm text-muted-foreground">{vault.t(K.WorkspaceMobileVaultId)}</dt>
          <dd class="mt-1 select-text font-mono text-sm [overflow-wrap:anywhere]">{vault.activeVault.storeId}</dd>
        </div>
      {/if}
    </dl>
  {:else}
    <p class="section-label">{vault.t(K.WorkspaceNavMore)}</p>
    <h1 class="mb-5 text-2xl font-semibold tracking-tight">{vault.t(K.SettingsTitle)}</h1>
    <h2 class="section-label">{vault.t(K.WorkspaceSectionVaults)}</h2>
    <Button variant="plain" class="nk-phone-row" onclick={manageVaults} data-testid="mobile-manage-vaults">
      <Vault class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span class="flex-1">{vault.t(K.VaultSwitcherManageVaults)}</span>
      <ChevronRight class="size-4" aria-hidden="true" />
    </Button>
    {#if snapshot || vault.activeVault.kind === ActiveVaultKind.Open}
      <Button variant="plain" class="nk-phone-row" onclick={() => shell.open(MobileLocalPage.Advanced)} data-testid="mobile-advanced">
        <Fingerprint class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="flex-1">{vault.t(K.WorkspaceMobileAdvanced)}</span>
        <ChevronRight class="size-4" aria-hidden="true" />
      </Button>
    {/if}
    <h2 class="section-label mt-5">{vault.t(K.SettingsThisBrowser)}</h2>
    <div class="nk-phone-row py-0">
      <Globe class="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span class="flex-1">{vault.t(K.SettingsLanguage)}</span>
      <HeaderLanguageSelect locale={vault.locale} label={vault.t(K.SettingsLanguage)} onselect={selectLanguage} quiet />
    </div>
    {#if presence}
      <Button variant="plain" class="nk-phone-row" data-testid="mobile-theme" onclick={() => presence && presence.theme.toggle()} aria-label={vault.t(dark ? K.AppSwitchLight : K.AppSwitchDark)}>
        {#if dark}<Moon class="size-5 text-muted-foreground" aria-hidden="true" />{:else}<Sun class="size-5 text-muted-foreground" aria-hidden="true" />{/if}
        <span class="flex-1">{vault.t(K.WorkspaceMobileTheme)}</span>
        <span class="text-sm text-muted-foreground">{vault.t(dark ? K.AppSwitchLight : K.AppSwitchDark)}</span>
      </Button>
    {/if}
    <h2 class="section-label mt-5">{vault.t(K.WorkspaceMobileMoreApp)}</h2>
    <Button variant="plain" class="nk-phone-row" data-testid="mobile-help" onclick={() => vault.openHelp()}>
      <CircleHelp class="size-5 text-muted-foreground" aria-hidden="true" />
      <span class="flex-1">{vault.t(K.AppHelp)}</span>
      <ChevronRight class="size-4" aria-hidden="true" />
    </Button>
    {#if releases}
      <Button variant="plain" class="nk-phone-row" data-testid="dashboard-nook-versions" onclick={() => shell.open(MobileLocalPage.Versions)}>
        <Tag class="size-5 text-muted-foreground" aria-hidden="true" />
        <span class="flex-1">{vault.t(K.ReleaseCatalogVersions)}</span>
        <ChevronRight class="size-4" aria-hidden="true" />
      </Button>
    {/if}
    <a class="nk-phone-row" href={LOGS_PATH} target="_blank" rel="noopener" data-testid="keyring-app-logs">
      <ScrollText class="size-5 text-muted-foreground" aria-hidden="true" />
      <span class="flex-1">{vault.t(K.SettingsAppLogs)}</span>
      <ExternalLink class="size-4" aria-hidden="true" />
    </a>
    <SiteFooter {vault} menu />
    <div class="mt-5 border border-destructive/40 p-1" data-testid="keyring-data-cleanup">
      <BrowserDataCleanup {vault} picker />
    </div>
  {/if}
</div>

<style>
  .section-label {
    margin-bottom: 0.5rem;
    color: var(--muted-foreground);
    font: 500 0.75rem/1.4 var(--font-mono);
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }
</style>
