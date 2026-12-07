<script lang="ts">
  import AppHeaderFrame from './AppHeaderFrame.svelte'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { BookOpen, ChevronDown, EllipsisVertical, Lock, Moon, Sun } from '@lucide/svelte'
  import {
    configured_vault_application_is_simple,
    configured_vault_application_is_sentinel,
    VaultType,
    simple_vault_app_url,
  } from '$app-wasm'
  import { LocaleCatalogSource } from '$lib/vault/locale'
  import type { NookAppLocale } from '$app-wasm'
  import HeaderLanguageSelect from '$lib/components/HeaderLanguageSelect.svelte'
  import NookLogo from '$lib/components/NookLogo.svelte'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import { LogoSize } from '$lib/components/nook-logo-state'
  import { Button } from '$lib/components/ui/button'
  import { ColorMode } from '$lib/app/theme'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunStage, WorkspaceSection } from '$lib/vault/state/ui.svelte'

  const IS_SENTINEL_APP = configured_vault_application_is_sentinel()
  const SIMPLE_VAULT_APP_URL = simple_vault_app_url(
    import.meta.env.VITE_SIMPLE_APP_URL || '',
  )

  let {
    vault,
    colorMode,
    shellWidth,
    legalPageOpen,
    logsPage,
    extensionConnectRoute,
    workspaceAvailable,
    onNavigateHome,
    onToggleColorMode,
  }: {
    vault: VaultState
    colorMode: ColorMode
    shellWidth: string
    legalPageOpen: boolean
    logsPage: boolean
    extensionConnectRoute: boolean
    workspaceAvailable: boolean
    onNavigateHome: () => void
    onToggleColorMode: () => void
  } = $props()

  async function selectLocale(newLocale: NookAppLocale) {
    const request: Parameters<typeof vault.updateLocale>[0] = {
      newLocale,
      catalogSource: vault.hasManager ? LocaleCatalogSource.Engine : LocaleCatalogSource.Bundled,
    }
    const updated = await vault.updateLocale(request)
    if (updated.isErr()) {
      vault.errorMsg = vault.t(updated.error.translationKey)
      return false
    }
    return true
  }

  const authenticatedSessionControlsVisible = $derived(
    vault.isAuthenticated &&
      !vault.helpOpen &&
      !vault.accessCheckOpen &&
      !legalPageOpen,
  )
  const identitiesLinkVisible = $derived(
    authenticatedSessionControlsVisible &&
      workspaceAvailable &&
      !logsPage &&
      !extensionConnectRoute,
  )
  const setupVaultName = $derived.by(() => {
    if (
      IS_SENTINEL_APP ||
      logsPage ||
      legalPageOpen ||
      extensionConnectRoute ||
      vault.accessCheckOpen ||
      vault.helpOpen ||
      vault.guidedKeyringInvite ||
      vault.enrollmentFromUrlPending ||
      vault.keyringRecoveryOpen ||
      vault.vaultArchitecture.vault_type !== VaultType.Simple
    )
      return ''
    if (!vault.isAuthenticated) {
      return vault.firstRun === FirstRunStage.Vault
        ? vault.t(I18N_KEYS.FirstRunGuidePersonalVault)
        : ''
    }
    const [entry] = vault.localVaults
    if (
      vault.localVaults.length !== 1 ||
      !entry ||
      (vault.workspaceSection !== WorkspaceSection.Setup &&
        vault.workspaceSection !== WorkspaceSection.AddDevice)
    )
      return ''
    return entry.display_label(vault.t(I18N_KEYS.LoginVaultPickerUnnamed))
  })
  const guidedSetup = $derived(
    Boolean(vault.guidedKeyringInvite) ||
      (workspaceAvailable &&
        vault.workspaceSection === WorkspaceSection.Setup &&
        Boolean(setupVaultName)),
  )
  let mobileToolsOpen = $state(false)
  let mobileToolsRoot = $state<HTMLDivElement>()
  let mobileToolsTrigger = $state<HTMLButtonElement>()

  function closeMobileTools(restoreFocus = false): void {
    mobileToolsOpen = false
    if (restoreFocus) mobileToolsTrigger?.focus()
  }

  function handleMobileToolsDocumentClick(event: MouseEvent): void {
    const target = event.target
    if (
      !mobileToolsRoot ||
      !(target instanceof Node) ||
      !mobileToolsRoot.contains(target)
    )
      closeMobileTools()
  }

  function handleMobileToolsDocumentKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') closeMobileTools(true)
  }

  $effect(() => {
    if (!mobileToolsOpen) return
    document.addEventListener('click', handleMobileToolsDocumentClick)
    document.addEventListener('keydown', handleMobileToolsDocumentKeydown)
    return () => {
      document.removeEventListener('click', handleMobileToolsDocumentClick)
      document.removeEventListener('keydown', handleMobileToolsDocumentKeydown)
    }
  })

  function navigateToSiblingApp(event: MouseEvent) {
    event.preventDefault()
    vault.lockVault()
    window.location.assign(SIMPLE_VAULT_APP_URL)
  }
</script>

<AppHeaderFrame {shellWidth}>
    <div class="flex min-w-0 flex-1 items-center gap-3 max-[400px]:gap-1">
      {#if identitiesLinkVisible}
        <button
          type="button"
          class="flex min-w-0 items-center gap-2.5 rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          data-testid="header-identities-btn"
          aria-label={vault.t(I18N_KEYS.WorkspaceNavShortVaults)}
          title={vault.t(I18N_KEYS.WorkspaceNavShortVaults)}
          onclick={() => vault.openSection(WorkspaceSection.Identities)}
        >
          <NookLogo
            {colorMode}
            size={LogoSize.Small}
            class="overflow-hidden rounded-lg"
          />
          <span
            class="hidden text-[0.9375rem] font-semibold tracking-tight text-foreground sm:inline"
            >Nook</span
          >
        </button>
      {:else}
        <NookLogo
          {colorMode}
          size={LogoSize.Small}
          class="overflow-hidden rounded-lg"
        />
        <span
          class="hidden text-[0.9375rem] font-semibold tracking-tight text-foreground sm:inline"
          >Nook</span
        >
      {/if}
      {#if configured_vault_application_is_simple()}
        <a class="nk-cut-foot inline-flex min-h-11 min-w-0 items-center justify-center gap-1.5 rounded-lg border border-border/70 bg-background/60 px-3 text-sm font-medium leading-tight text-muted-foreground transition-colors hover:border-border hover:bg-accent hover:text-foreground focus-visible:bg-accent focus-visible:text-foreground max-[400px]:gap-1 max-[400px]:px-1.5 max-[360px]:gap-0.5 max-[360px]:px-1 max-[360px]:text-xs" href={simpleReleaseArchive.localizedHref(vault.locale)} onclick={simpleReleaseArchive.open} data-testid="header-releases-link">
          <span class="min-w-0">{vault.t(I18N_KEYS.ReleaseCatalogNavigation)}</span>
          <ChevronDown class="size-3.5 shrink-0 max-[400px]:size-3 max-[360px]:size-2.5" aria-hidden="true" />
        </a>
      {/if}
      {#if setupVaultName}
        <span
          class="min-w-0 truncate border-l border-border pl-3 text-sm font-semibold"
          data-testid="setup-header-vault">{setupVaultName}</span
        >
      {/if}
    </div>

    <div class="app-header-tools flex shrink-0 items-center gap-2 max-[360px]:gap-0.5">
      {#if authenticatedSessionControlsVisible}
        {#if !guidedSetup}
          <Button
            type="button"
            variant="outline"
            size="sm"
            class="hidden h-10 rounded-lg border-border/40 bg-background/60 px-3.5 text-sm text-muted-foreground sm:inline-flex sm:bg-background [&_svg]:size-4"
            data-testid="header-lock-vault-btn"
            title={vault.t(I18N_KEYS.WorkspaceLock)}
            disabled={vault.isVerifying || vault.isInitializing}
            onclick={() => vault.lockIdentity()}
          >
            <Lock class="size-4" />
            <span class="hidden sm:inline"
              >{vault.t(I18N_KEYS.WorkspaceLock)}</span
            >
          </Button>
          <div
            class="mx-0.5 hidden h-6 w-px shrink-0 bg-border/60 sm:block"
            aria-hidden="true"
          ></div>
        {/if}
        <div bind:this={mobileToolsRoot} class="relative sm:hidden">
          <button
            bind:this={mobileToolsTrigger}
            type="button"
            class="nk-cut-foot inline-flex size-10 items-center justify-center rounded-lg border border-border/40 bg-background/60 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:outline-hidden"
            data-help-return
            data-testid="header-mobile-tools-btn"
            aria-label={vault.t(I18N_KEYS.SettingsTitle)}
            aria-haspopup="true"
            aria-expanded={mobileToolsOpen}
            aria-controls="header-mobile-tools"
            onclick={() => {
              mobileToolsOpen = !mobileToolsOpen
            }}
          >
            <EllipsisVertical class="size-4" />
          </button>

          {#if mobileToolsOpen}
            <div
              id="header-mobile-tools"
              role="group"
              aria-label={vault.t(I18N_KEYS.SettingsTitle)}
              data-testid="header-mobile-tools"
              class="absolute right-0 top-full z-50 mt-1.5 w-56 space-y-1 rounded-lg border border-border/60 bg-popover p-1.5 shadow-md"
            >
              <div
                class="flex min-h-11 items-center justify-between gap-3 rounded-md px-2.5 py-1.5 text-sm text-muted-foreground"
              >
                <span>{vault.t(I18N_KEYS.SettingsSelectLanguage)}</span>
                <HeaderLanguageSelect locale={vault.locale} label={vault.t(I18N_KEYS.SettingsSelectLanguage)} onselect={selectLocale} />
              </div>
              <button
                type="button"
                class="flex min-h-11 w-full items-center gap-2.5 rounded-md px-3 py-2 text-left text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                data-testid="header-mobile-theme-toggle-btn"
                onclick={() => {
                  closeMobileTools()
                  onToggleColorMode()
                }}
              >
                {#if colorMode === ColorMode.Dark}
                  <Sun class="size-4 shrink-0" />
                  <span>{vault.t(I18N_KEYS.AppSwitchLight)}</span>
                {:else}
                  <Moon class="size-4 shrink-0" />
                  <span>{vault.t(I18N_KEYS.AppSwitchDark)}</span>
                {/if}
              </button>
              <button
                type="button"
                class="flex min-h-11 w-full items-center gap-2.5 rounded-md px-3 py-2 text-left text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                data-testid="header-mobile-help-open-btn"
                onclick={() => {
                  closeMobileTools()
                  vault.openHelp()
                }}
              >
                <BookOpen class="size-4 shrink-0" />
                <span>{vault.t(I18N_KEYS.AppHelp)}</span>
              </button>
              {#if !guidedSetup}
                <button
                  type="button"
                  class="flex min-h-11 w-full items-center gap-2.5 rounded-md px-3 py-2 text-left text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-50"
                  data-testid="header-mobile-lock-vault-btn"
                  disabled={vault.isVerifying || vault.isInitializing}
                  onclick={() => {
                    closeMobileTools()
                    vault.lockIdentity()
                  }}
                >
                  <Lock class="size-4 shrink-0" />
                  <span>{vault.t(I18N_KEYS.WorkspaceLock)}</span>
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      <div
        class={authenticatedSessionControlsVisible
          ? 'hidden sm:block'
          : 'block'}
      >
        <HeaderLanguageSelect locale={vault.locale} label={vault.t(I18N_KEYS.SettingsSelectLanguage)} onselect={selectLocale} />
      </div>

      {#if IS_SENTINEL_APP}
        <a
          href={SIMPLE_VAULT_APP_URL}
          class="nk-cut-foot hidden h-10 items-center rounded-lg border border-border/40 bg-background/60 px-3 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground lg:inline-flex"
          data-testid="sibling-vault-app-link"
          onclick={navigateToSiblingApp}
        >
          {vault.t(I18N_KEYS.AppOpenSimpleApp)}
        </a>
      {/if}

      <button
        type="button"
        class="nk-cut-foot size-10 items-center justify-center rounded-lg border border-border/40 bg-background/60 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground sm:bg-background/70 {authenticatedSessionControlsVisible
          ? 'hidden sm:inline-flex'
          : 'inline-flex'}"
        aria-label={colorMode === ColorMode.Dark
          ? vault.t(I18N_KEYS.AppSwitchLight)
          : vault.t(I18N_KEYS.AppSwitchDark)}
        title={colorMode === ColorMode.Dark
          ? vault.t(I18N_KEYS.AppSwitchLight)
          : vault.t(I18N_KEYS.AppSwitchDark)}
        data-testid="theme-toggle-btn"
        onclick={onToggleColorMode}
      >
        {#if colorMode === ColorMode.Dark}
          <Sun class="size-4" />
        {:else}
          <Moon class="size-4" />
        {/if}
      </button>

      <a
        href="https://github.com/meta-secret/nook"
        target="_blank"
        rel="noreferrer"
        class="nk-cut-foot h-10 items-center justify-center gap-2 rounded-lg border border-border/40 bg-background/60 px-3 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground sm:bg-background {vault.isAuthenticated
          ? 'hidden w-10 sm:inline-flex'
          : 'inline-flex px-3.5'}"
        aria-label={vault.t(I18N_KEYS.AppGithubAria)}
        title={vault.t(I18N_KEYS.AppGithubTitle)}
        data-testid="github-source-link"
      >
        <svg
          class="size-4"
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
        >
          <path
            d="M12 2C6.48 2 2 6.59 2 12.25c0 4.52 2.86 8.36 6.84 9.72.5.09.68-.22.68-.49 0-.24-.01-.89-.01-1.75-2.78.62-3.37-1.37-3.37-1.37-.45-1.18-1.11-1.49-1.11-1.49-.91-.64.07-.63.07-.63 1 .07 1.53 1.06 1.53 1.06.9 1.57 2.36 1.12 2.93.86.09-.67.35-1.12.64-1.38-2.22-.26-4.56-1.14-4.56-5.07 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.3.1-2.71 0 0 .84-.28 2.75 1.05A9.32 9.32 0 0 1 12 6.98c.85 0 1.71.12 2.51.35 1.91-1.33 2.75-1.05 2.75-1.05.55 1.41.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.94-2.34 4.81-4.57 5.07.36.32.68.94.68 1.9 0 1.37-.01 2.47-.01 2.81 0 .27.18.59.69.49A10.13 10.13 0 0 0 22 12.25C22 6.59 17.52 2 12 2Z"
          />
        </svg>
        <span class={vault.isAuthenticated ? 'sr-only' : 'hidden sm:inline'}
          >GitHub</span
        >
      </a>

      {#if legalPageOpen || logsPage || extensionConnectRoute}
        <BackButton
          label={vault.t(I18N_KEYS.AppBack)}
          testId="legal-header-back"
          onBack={onNavigateHome}
        />
      {:else if vault.accessCheckOpen}
        <BackButton
          label={vault.t(I18N_KEYS.AppBack)}
          testId="access-check-header-close"
          onBack={() => new VaultWorkspaceActions(vault).closeAccessCheck()}
        />
      {:else if !vault.helpOpen}
        <Button
          type="button"
          variant="outline"
          size="sm"
          class="h-10 rounded-lg border-border/40 bg-background/60 px-3.5 text-sm text-muted-foreground sm:bg-background [&_svg]:size-4 {vault.isAuthenticated
            ? 'hidden sm:inline-flex'
            : ''}"
          aria-label={vault.t(I18N_KEYS.AppHelp)}
          data-help-return
          data-testid="help-open-btn"
          onclick={() => vault.openHelp()}
        >
          <BookOpen class="size-4" />
          <span class="hidden sm:inline">{vault.t(I18N_KEYS.AppHelp)}</span>
        </Button>
      {/if}
    </div>
</AppHeaderFrame>
