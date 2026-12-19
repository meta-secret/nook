<script lang="ts">
  import { tick } from 'svelte'
  import MobileChoicePage from '../mobile-shell/MobileChoicePage.svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { WelcomeHeader } from './welcome-header.svelte'
  import SiteFooter from '$lib/components/SiteFooter.svelte'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
  import AppHeaderFrame from './AppHeaderFrame.svelte'
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import { BookOpen, Ellipsis, EllipsisVertical, Lock, Moon, Sun } from '@lucide/svelte'
  import {
    configured_vault_application_is_sentinel,
    VaultType,
    simple_vault_app_url,
  } from '$app-wasm'
  import type { NookAppLocale } from '$app-wasm'
  import HeaderLanguageSelect from '$lib/components/HeaderLanguageSelect.svelte'
  import NookLogo from '$lib/components/NookLogo.svelte'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import { ColorMode } from '$lib/app/theme'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'

  const welcomeHeader = WelcomeHeader.current()
  const phoneWelcome = $derived(welcomeHeader?.compact === true)
  const desktopDiagram = $derived(welcomeHeader?.desktopDiagram === true)
  const brandClass = $derived(phoneWelcome
    ? 'flex shrink-0 items-center gap-2'
    : 'flex shrink-0 items-center gap-2 max-sm:flex-col max-sm:gap-0')
  const toolbarOptions: Parameters<typeof buttonVariants>[0] = {
    variant: 'header-tool',
  }
  const toolClass = buttonVariants(toolbarOptions)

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
    }
    const updated = await vault.updateLocale(request)
    if (updated.isErr()) {
      vault.errorMsg = vault.t(updated.error.translationKey)
      return false
    }
    return true
  }

  type ThemeAction = {
    readonly label: I18nKey
    readonly icon: typeof Sun
  }
  const themeActions: Record<ColorMode, ThemeAction> = {
    [ColorMode.Light]: { label: I18N_KEYS.AppSwitchDark, icon: Moon },
    [ColorMode.Dark]: { label: I18N_KEYS.AppSwitchLight, icon: Sun },
  }
  const themeAction = $derived(themeActions[colorMode])
  const themeLabel = $derived(vault.t(themeAction.label))
  const toolsLabel = $derived(
    vault.t(
      phoneWelcome ? I18N_KEYS.SettingsMoreOptions : I18N_KEYS.SettingsTitle,
    ),
  )
  const authenticatedSessionControlsVisible = $derived(
    vault.isAuthenticated &&
      !vault.helpOpen &&
      !vault.accessCheckOpen &&
      !legalPageOpen,
  )
  const keyringsLinkVisible = $derived(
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
    if (!vault.isAuthenticated) return ''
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
  const mobileToolsTrigger = new FormControlFocus<HTMLButtonElement>()

  // A lock or account transition may reuse the mounted returning screen.
  // Actions and pending focus belong only to the session that opened them.
  let returningEpoch: number | false = false
  $effect(() => {
    if (returningEpoch !== false && vault.sessionEpoch !== returningEpoch)
      welcomeHeader?.closeReturningTools()
    returningEpoch = vault.sessionEpoch
  })

  async function backToReturningVault(): Promise<void> {
    welcomeHeader?.closeReturningTools()
    await tick()
    mobileToolsTrigger.focus()
  }

  function closeMobileTools(restoreFocus = false): void {
    if (welcomeHeader?.returningToolsOpen) {
      if (restoreFocus) void backToReturningVault()
      else welcomeHeader.closeReturningTools()
      return
    }
    mobileToolsOpen = false
    if (restoreFocus) mobileToolsTrigger.focus()
  }

  function handleMobileToolsDocumentClick(event: MouseEvent): void {
    // A menu action can replace its own button before this click bubbles.
    if (!mobileToolsRoot || !event.composedPath().includes(mobileToolsRoot))
      closeMobileTools()
  }

  function handleMobileToolsDocumentKeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.defaultPrevented) return
    // The page behind the tools listens for Escape on window.
    event.preventDefault()
    closeMobileTools(true)
  }

  $effect(() => {
    if (!mobileToolsOpen) return
    if (desktopDiagram || welcomeHeader?.returningTools || (!phoneWelcome && !authenticatedSessionControlsVisible)) {
      mobileToolsOpen = false
      return
    }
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

{#snippet themeIcon()}
  <themeAction.icon class="size-4 shrink-0" aria-hidden="true" />
{/snippet}

{#snippet githubMark()}
        <svg
          class="size-5"
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
        >
          <path
            d="M12 2C6.48 2 2 6.59 2 12.25c0 4.52 2.86 8.36 6.84 9.72.5.09.68-.22.68-.49 0-.24-.01-.89-.01-1.75-2.78.62-3.37-1.37-3.37-1.37-.45-1.18-1.11-1.49-1.11-1.49-.91-.64.07-.63.07-.63 1 .07 1.53 1.06 1.53 1.06.9 1.57 2.36 1.12 2.93.86.09-.67.35-1.12.64-1.38-2.22-.26-4.56-1.14-4.56-5.07 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.3.1-2.71 0 0 .84-.28 2.75 1.05A9.32 9.32 0 0 1 12 6.98c.85 0 1.71.12 2.51.35 1.91-1.33 2.75-1.05 2.75-1.05.55 1.41.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.94-2.34 4.81-4.57 5.07.36.32.68.94.68 1.9 0 1.37-.01 2.47-.01 2.81 0 .27.18.59.69.49A10.13 10.13 0 0 0 22 12.25C22 6.59 17.52 2 12 2Z"
          />
        </svg>
{/snippet}

{#snippet tools()}
  <div
    class="flex min-h-11 items-center justify-between gap-3 rounded-md px-2.5 py-1.5 text-sm text-muted-foreground"
  >
    <span>{vault.t(I18N_KEYS.SettingsSelectLanguage)}</span>
    <HeaderLanguageSelect locale={vault.locale} label={vault.t(I18N_KEYS.SettingsSelectLanguage)} onselect={selectLocale} />
  </div>
  <Button
    variant="menu-action"
    data-testid="header-mobile-theme-toggle-btn"
    onclick={() => {
      closeMobileTools(phoneWelcome)
      onToggleColorMode()
    }}
  >
    {@render themeIcon()}
    <span>{themeLabel}</span>
  </Button>
  <Button
    variant="menu-action"
    data-testid="header-mobile-help-open-btn"
    onclick={() => {
      closeMobileTools()
      vault.openHelp()
    }}
  >
    <BookOpen class="size-4 shrink-0" />
    <span>{vault.t(I18N_KEYS.AppHelp)}</span>
  </Button>
  {#if !phoneWelcome || extensionConnectRoute}
    <a
      href="https://github.com/meta-secret/nook"
      {...phoneWelcome ? { 'data-testid': 'github-source-link' } : {}}
      target="_blank"
      rel="noreferrer"
      class="flex min-h-11 items-center gap-2.5 rounded-[var(--button-radius)] px-3 text-sm text-muted-foreground hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
      aria-label={vault.t(I18N_KEYS.AppGithubAria)}
    >
      {@render githubMark()}
      {vault.t(I18N_KEYS.AppGithubTitle)}
    </a>
  {/if}
  {#if phoneWelcome}
    <KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Inline} />
    {#if !extensionConnectRoute}
      <SiteFooter {vault} menu />
    {/if}
  {/if}
  {#if authenticatedSessionControlsVisible && !guidedSetup && !welcomeHeader?.returningTools}
    <Button
      variant="menu-action"
      data-testid="header-mobile-lock-vault-btn"
      disabled={vault.isVerifying || vault.isInitializing}
      onclick={() => {
        closeMobileTools()
        vault.lockKeyring()
      }}
    >
      <Lock class="size-4 shrink-0" />
      <span>{vault.t(I18N_KEYS.WorkspaceLock)}</span>
    </Button>
  {/if}
{/snippet}

{#if welcomeHeader?.returningTools && welcomeHeader.returningToolsOpen}
  <MobileChoicePage
    title={toolsLabel}
    backLabel={vault.t(I18N_KEYS.CommonBack)}
    testId="header-mobile-tools"
    onClose={backToReturningVault}
  >
    {@render welcomeHeader.returningTools(() => closeMobileTools())}
    <div class="app-header-tools min-w-0 space-y-1 border-t border-dotted pt-2">
      {@render tools()}
    </div>
  </MobileChoicePage>
{:else}
  <AppHeaderFrame {shellWidth}>
    <div class="flex min-w-0 flex-1 items-center gap-2 max-[400px]:gap-1">
      {#snippet brand()}
        <NookLogo />
        <span class="{phoneWelcome ? '' : 'hidden'} text-[0.9375rem] font-semibold tracking-tight text-foreground sm:inline">Nook</span>
      {/snippet}
      {#if keyringsLinkVisible}
        <Button
          variant="plain"
          class="{brandClass} min-h-11 min-w-11 justify-center rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          data-testid="header-keyrings-btn"
          aria-label={vault.t(I18N_KEYS.WorkspaceNavAllIdentities)}
          title={vault.t(I18N_KEYS.WorkspaceNavAllIdentities)}
          onclick={() => vault.openSection(WorkspaceSection.Keyrings)}
        >
          {@render brand()}
        </Button>
      {:else}
        <div class={brandClass}>
          {@render brand()}
        </div>
      {/if}
      {#if setupVaultName}
        <span
          class="min-w-0 truncate border-l border-border pl-3 text-sm font-semibold"
          data-testid="setup-header-vault">{setupVaultName}</span
        >
      {/if}
    </div>

    <div class="app-header-tools relative flex shrink-0 items-center gap-0 sm:gap-0.5">
      {#if authenticatedSessionControlsVisible || phoneWelcome}
        {#if !guidedSetup && !phoneWelcome}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            class="{desktopDiagram ? 'inline-flex' : 'hidden md:inline-flex'} h-11 px-2.5 text-muted-foreground"
            data-testid="header-lock-vault-btn"
            title={vault.t(I18N_KEYS.WorkspaceLock)}
            disabled={vault.isVerifying || vault.isInitializing}
            onclick={() => vault.lockKeyring()}
          >
            <Lock class="size-4" />
            <span class="hidden sm:inline"
              >{vault.t(I18N_KEYS.WorkspaceLock)}</span
            >
          </Button>
          <div
            class="mx-0.5 hidden h-6 w-px shrink-0 bg-border/60 md:block"
            aria-hidden="true"
          ></div>
        {/if}
        {#if !desktopDiagram}
          <div bind:this={mobileToolsRoot} class="{phoneWelcome ? '' : 'relative'} md:hidden">
            <Button
              {@attach mobileToolsTrigger.attach}
              variant="header-tool"
              class="inline-flex"
              data-help-return
              id="header-mobile-tools-btn"
              data-testid="header-mobile-tools-btn"
              aria-label={toolsLabel}
              {...welcomeHeader?.returningTools ? {} : {
                'aria-haspopup': 'true',
                'aria-expanded': mobileToolsOpen,
                'aria-controls': 'header-mobile-tools',
              }}
              onclick={() => {
                if (welcomeHeader?.returningTools) welcomeHeader.openReturningTools()
                else mobileToolsOpen = !mobileToolsOpen
              }}
            >
              {#if phoneWelcome}
                <Ellipsis class="size-5" aria-hidden="true" />
              {:else}
                <EllipsisVertical class="size-4" />
              {/if}
            </Button>

            {#if mobileToolsOpen && !welcomeHeader?.returningTools}
              <div
                id="header-mobile-tools"
                role="group"
                aria-label={toolsLabel}
                data-testid="header-mobile-tools"
                class="absolute right-0 top-full z-50 mt-1.5 max-h-[calc(100dvh-var(--app-header-height)-1rem)] {phoneWelcome ? 'w-80' : 'w-60'} max-w-[calc(100vw-2rem)] space-y-1 overflow-y-auto overscroll-contain rounded-lg border border-border/60 bg-popover p-1.5 shadow-md"
              >
                {@render tools()}
              </div>
            {/if}
          </div>
        {/if}
      {/if}

      {#if !phoneWelcome}
        <div
          class={authenticatedSessionControlsVisible && !desktopDiagram
            ? 'hidden md:block'
            : 'block'}
        >
          <HeaderLanguageSelect quiet locale={vault.locale} label={vault.t(I18N_KEYS.SettingsSelectLanguage)} onselect={selectLocale} />
        </div>

        {#if IS_SENTINEL_APP}
          <a
            href={SIMPLE_VAULT_APP_URL}
            class="hidden h-10 items-center rounded-[var(--button-radius)] border border-border/40 bg-background/60 px-3 text-sm font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground lg:inline-flex"
            data-testid="sibling-vault-app-link"
            onclick={navigateToSiblingApp}
          >
            {vault.t(I18N_KEYS.AppOpenSimpleApp)}
          </a>
        {/if}

        <Button
          variant="header-tool"
          class={authenticatedSessionControlsVisible && !desktopDiagram
            ? 'hidden md:inline-flex'
            : 'inline-flex'}
          aria-label={themeLabel}
          title={themeLabel}
          data-testid="theme-toggle-btn"
          onclick={onToggleColorMode}
        >
          {@render themeIcon()}
        </Button>

        <span class="mx-1 hidden h-5 w-px bg-border md:block" aria-hidden="true"></span>
        <a
          href="https://github.com/meta-secret/nook"
          target="_blank"
          rel="noreferrer"
          class={[
            toolClass,
            vault.isAuthenticated && !desktopDiagram ? 'hidden md:inline-flex' : 'inline-flex',
          ]}
          aria-label={vault.t(I18N_KEYS.AppGithubAria)}
          title={vault.t(I18N_KEYS.AppGithubTitle)}
          data-testid="github-source-link"
        >
          {@render githubMark()}
        </a>
      {/if}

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
      {:else if !phoneWelcome && !vault.helpOpen}
        <Button
          type="button"
          variant="ghost"
          size="sm"
          class="h-11 min-w-11 px-2.5 text-muted-foreground {vault.isAuthenticated && !desktopDiagram
            ? 'hidden md:inline-flex'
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
{/if}
