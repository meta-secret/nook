<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Combobox } from 'bits-ui'
  import { Search, Check, ChevronDown } from '@lucide/svelte'
  import { tick, type ComponentProps, type Snippet } from 'svelte'
  import { type SecretOperationResult } from '$lib/vault/secret-operation-failure'
  import type { PasswordFileImportInput } from '$lib/vault/secret-imports.svelte'
  type BitwardenVaultImport = {
    readonly json: string
    readonly password: string
  }
  type AuthenticatorMigrationUriCollection = string[]

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import { ArrowRight } from '@lucide/svelte'
  import ManageSection from '$lib/components/settings/ManageSection.svelte'
  import AuthStorage from '$lib/components/AuthStorage.svelte'
  import VaultAdminVaults from '$lib/components/VaultAdminVaults.svelte'
  import KeyringMountsPanel from '$lib/components/keyring-control/KeyringMountsPanel.svelte'
  import PasswordManagerImportPanel from '$lib/components/PasswordManagerImportPanel.svelte'
  import { PASSWORD_IMPORT_PRESETS } from '$lib/components/password-manager-import-presets'
  import BitwardenImportPanel from '$lib/components/BitwardenImportPanel.svelte'
  import GoogleAuthenticatorImportPanel from '$lib/components/GoogleAuthenticatorImportPanel.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import type { NookImportResult } from '$lib/nook'
  import type { ProviderKind, StorageProvider } from '$lib/auth/providers'
  import {
    LoginSetupKind,
    type LoginSetup,
  } from '$lib/vault/state/provider.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import type { NookManualProviderSync } from '$app-wasm'

  let {
    vault,
    isVerifying,
    isInitializing,
    syncProviders,
    manualProviderSync,
    isAuthenticated,
    isSaving,
    addProviderOpen = false,
    cloudSetup = false,
    phone = false,
    loginSetup,
    onReconnect,
    onSyncProvider,
    onBeginAddProvider,
    onCancelAddProvider,
    onBeginSetup,
    onCancelSetup,
    onRemoveProvider,
    onImportBitwarden,
    onImportKeePassXc,
    onImportLastPass,
    onImportKeeper,
    onImportOnePassword,
    onImportApplePasswords,
    onImportChromePasswords,
    onImportDashlane,
    onImportGoogleAuthenticator,
    onImportProtonPass,
    onCreateVault,
    vaultBack,
    section,
  }: {
    vault: VaultState
    isVerifying: boolean
    isInitializing: boolean
    syncProviders: StorageProvider[]
    manualProviderSync: NookManualProviderSync
    isAuthenticated: boolean
    isSaving: boolean
    addProviderOpen?: boolean
    cloudSetup?: boolean
    /** MobileSync already explains the scope above its provider list. */
    phone?: boolean
    loginSetup: LoginSetup
    onReconnect: () => void | Promise<void>
    onSyncProvider?: (id: string) => void | Promise<void>
    onBeginAddProvider?: () => void
    onCancelAddProvider?: () => void
    onBeginSetup: (kind: ProviderKind) => void
    onCancelSetup: () => void
    onRemoveProvider?: (id: string) => void | Promise<void>
    onImportBitwarden: (
      args: BitwardenVaultImport,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportKeePassXc: (
      request: PasswordFileImportInput,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportLastPass: (
      csv: string,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportKeeper: (
      request: PasswordFileImportInput,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportOnePassword: (
      archive: Uint8Array,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportApplePasswords: (
      exportBytes: Uint8Array,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportChromePasswords: (
      csv: string,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportDashlane: (
      exportBytes: Uint8Array,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportGoogleAuthenticator: (
      migrationUris: AuthenticatorMigrationUriCollection,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onImportProtonPass: (
      request: PasswordFileImportInput,
    ) => Promise<SecretOperationResult<NookImportResult>>
    /** Create a vault for this keyring; it opens once created. */
    onCreateVault: (label: string) => Promise<void>
    vaultBack?: Snippet
    section: WorkspaceSection
  } = $props()

  type AuthStorageOptionalProps = Partial<
    Pick<
      ComponentProps<typeof AuthStorage>,
      | 'onSyncProvider'
      | 'onBeginAddProvider'
      | 'onCancelAddProvider'
      | 'onRemoveProvider'
    >
  >
  const authStorageOptionalProps = $derived.by(() => {
    const props: AuthStorageOptionalProps = {}
    if (onSyncProvider) props.onSyncProvider = onSyncProvider
    if (onBeginAddProvider) props.onBeginAddProvider = onBeginAddProvider
    if (onCancelAddProvider) props.onCancelAddProvider = onCancelAddProvider
    if (onRemoveProvider) props.onRemoveProvider = onRemoveProvider
    return props
  })

  const featuredManagers = [
    { id: 'onepassword', title: I18N_KEYS.OnepasswordImportSource },
    { id: 'proton-pass', title: I18N_KEYS.ProtonPassImportSource },
    { id: 'bitwarden', title: I18N_KEYS.BitwardenImportSource },
    { id: 'lastpass', title: I18N_KEYS.LastpassImportSource },
  ] as const
  const categories = [
    { id: 'managers', title: I18N_KEYS.WorkspaceImportManagerExport, examples: featuredManagers.map(source => source.title) },
    { id: 'browsers', title: I18N_KEYS.WorkspaceImportBrowserPasswords, examples: [I18N_KEYS.ApplePasswordsImportSource, I18N_KEYS.ChromePasswordsImportSource] },
    { id: 'codes', title: I18N_KEYS.WorkspaceImportAuthenticatorCodes, examples: [I18N_KEYS.GoogleAuthenticatorImportSource] },
  ] as const
  type Category = (typeof categories)[number]
  const managers = [...featuredManagers,
    { id: 'dashlane', title: I18N_KEYS.DashlaneImportSource },
    { id: 'keeper', title: I18N_KEYS.KeeperImportSource },
    { id: 'keepassxc', title: I18N_KEYS.KeepassxcImportSource },
  ] as const
  const browsers = [
    { id: 'apple-passwords', title: I18N_KEYS.ApplePasswordsImportSource },
    { id: 'chrome-passwords', title: I18N_KEYS.ChromePasswordsImportSource },
  ] as const
  let selected = $state<Category | false>(false)
  let provider = $state('onepassword')
  const sources = $derived((selected && selected.id) === 'browsers' ? browsers : managers)
  const featured = $derived((selected && selected.id) === 'browsers' ? browsers : featuredManagers)
  const selectedSource = $derived(sources.find(source => source.id === provider) || sources[0])
  let pickerOpen = $state(false)
  let query = $state('')
  const additional = $derived(sources.filter(source => !featured.some(item => item.id === source.id)))
  const matches = $derived(additional.filter(source => vault.t(source.title).toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())))
  let categoryHeader = $state<HTMLDivElement>()
  let chooser = $state<HTMLDivElement>()

  async function chooseCategory(category: Category) {
    selected = category
    provider = category.id === 'browsers' ? browsers[0].id : managers[0].id
    await tick()
    categoryHeader?.querySelector('button')?.focus()
  }

  async function backToCategories() {
    const previous = (selected && selected.id)
    selected = false
    await tick()
    chooser?.querySelector<HTMLButtonElement>(`[data-category="${previous}"]`)?.focus()
  }

</script>

<div
  class="grid min-w-0 grid-cols-1 gap-6"
  data-testid="vault-admin-panel"
  data-section={section}
>
  {#if section === WorkspaceSection.Vaults}
    <VaultAdminVaults {vault} {isVerifying} {isInitializing} {onCreateVault} />
  {/if}

  {#if section === WorkspaceSection.Sync}
    <ManageSection
      compact
      title={vault.t(I18N_KEYS.WorkspaceSectionSync)}
      subtitle={phone || addProviderOpen || loginSetup.kind === LoginSetupKind.Active
        ? ''
        : vault.t(I18N_KEYS.WorkspaceSectionSyncDescription)}
      testId="storage-providers-section"
    >
      <AuthStorage
        {vault}
        embedded
        hostBack
        {cloudSetup}
        {syncProviders}
        {manualProviderSync}
        {isVerifying}
        {isInitializing}
        {addProviderOpen}
        {loginSetup}
        {onReconnect}
        {...authStorageOptionalProps}
        {onBeginSetup}
        {onCancelSetup}
      />
      {#if isAuthenticated && !cloudSetup}
        <KeyringMountsPanel {vault} />
      {/if}
    </ManageSection>
  {/if}

  {#if section === WorkspaceSection.Import}
    <ManageSection
      compact
      title={vault.t(I18N_KEYS.SettingsImportExport)}
      testId="vault-import-export-section"
    >
      <div class="max-w-2xl">
        {#if !selected}
          {@render vaultBack?.()}
          <h2 class="mb-3 text-2xl font-bold tracking-tight">{vault.t(I18N_KEYS.WorkspaceVaultPanelImport)}</h2>
          <div bind:this={chooser} class="@container grid gap-2">
            {#each categories as category (category.id)}
              <Button variant="plain" data-category={category.id} data-testid={`import-category-${category.id}`}
                class="group grid min-h-16 w-full grid-cols-[2.5rem_minmax(0,1fr)_1.5rem] items-center gap-x-3 gap-y-1.5 rounded-sm border border-border bg-background px-3 py-3 text-start hover:border-muted-foreground hover:bg-muted @min-[34rem]:grid-cols-[2.5rem_minmax(0,0.85fr)_minmax(0,1fr)_1.5rem] focus-visible:outline-1 focus-visible:-outline-offset-2 focus-visible:outline-foreground"
                onclick={() => chooseCategory(category)}>
                <svg viewBox="0 0 64 52" class="row-span-2 size-10 rounded-sm bg-muted p-1 text-foreground @min-[34rem]:row-span-1" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  {#if category.id === 'managers'}
                    <rect x="8" y="5" width="48" height="39" rx="4" />
                    <path d="M14 11h32l4 4v23H14zM6 15h7m-7 14h7m0 15v3m36-3v3" />
                    <circle cx="32" cy="25" r="8" /><path d="M32 15v6m10 4h-6m-4 10v-6m-10-4h6" />
                  {:else if category.id === 'browsers'}
                    <rect x="5" y="7" width="54" height="38" rx="3" /><path d="M6 17h52m-46-5h1m5 0h1m5 0h1" />
                    <circle cx="32" cy="31" r="10" /><ellipse cx="32" cy="31" rx="4" ry="10" /><path d="M23 31h18" />
                  {:else}
                    <rect x="18" y="2" width="28" height="48" rx="4" /><path d="M27 6h10m-7 39h4M11 20l-4-3m4 10H5m6 7-4 3m46-17 4-3m-4 10h6m-6 7 4 3" />
                    {#each [23, 30, 37] as x (x)}
                      <rect {x} y="20" width="4" height="4" rx=".5" /><rect {x} y="28" width="4" height="4" rx=".5" />
                    {/each}
                  {/if}
                </svg>
                <span class="text-sm font-semibold">{vault.t(category.title)}</span>
                <span class="col-start-2 row-start-2 flex flex-wrap gap-1 @min-[34rem]:col-start-3 @min-[34rem]:row-start-1">
                  {#each category.examples as example (example)}
                    <span class="rounded-sm bg-muted px-1.5 py-0.5 text-xs leading-snug text-muted-foreground">{vault.t(example)}</span>
                  {/each}
                </span>
                <span class="col-start-[-2] row-span-2 row-start-1 grid size-6 place-items-center rounded-full border border-border text-muted-foreground group-hover:text-foreground @min-[34rem]:row-span-1">
                  <ArrowRight class="size-3.5" aria-hidden="true" />
                </span>
              </Button>
            {/each}
          </div>
        {:else}
          <div class="mb-3 grid gap-2">
            <div class="flex items-center gap-3" bind:this={categoryHeader}>
              <BackButton label={vault.t(I18N_KEYS.CommonBack)} testId="import-category-back" onBack={backToCategories} />
              <h2 class="text-2xl font-bold tracking-tight">{vault.t(selected.title)}</h2>
            </div>
            {#if selected.id !== 'codes'}
              <p class="max-w-prose text-sm text-muted-foreground">{vault.t(I18N_KEYS.PasswordImportLead)}</p>
              <h3 class="mt-4 font-mono text-xs font-semibold uppercase tracking-widest text-muted-foreground">01 {vault.t(I18N_KEYS.PasswordImportSource)}</h3>
              <div class="flex min-w-0 items-center gap-1">
                <div class="flex min-w-0 items-center gap-1 overflow-x-auto py-1">
                {#each featured as source (source.id)}
                  {@const picked = provider === source.id}
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={isSaving}
                    aria-pressed={picked}
                    class="shrink-0 gap-1 rounded-sm border border-border bg-background px-2 hover:bg-muted hover:text-foreground aria-pressed:border-foreground/60 aria-pressed:bg-muted [&_svg]:size-3.5"
                    data-testid={`import-source-shortcut-${source.id}`}
                    onclick={() => provider = source.id}
                  >
                    {#if picked}<Check aria-hidden="true" />{/if}
                    {vault.t(source.title)}
                  </Button>
                {/each}
                </div>
              {#if additional.length}
              <Combobox.Root type="single" bind:value={provider} bind:open={pickerOpen} disabled={isSaving}
                allowDeselect={false} inputValue={pickerOpen ? query : featured.some(source => source.id === provider) ? vault.t(I18N_KEYS.PasswordImportMore) : vault.t(selectedSource.title)}
                onOpenChange={() => query = ''}>
                <div class="relative ml-auto h-9 shrink-0 {additional.some(source => source.id === provider) ? 'w-36' : 'w-24'}">
                  <Search class="pointer-events-none absolute z-10 top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
                  <Combobox.Input data-testid="import-source-select" aria-label={vault.t(selected.title)}
                    placeholder={vault.t(I18N_KEYS.PasswordImportSearchSources)}
                    onclick={() => pickerOpen = true}
                    oninput={(event) => { query = event.currentTarget.value; pickerOpen = true }}
                    class="absolute inset-y-0 right-0 h-9 border border-input bg-background pr-6 text-sm focus-visible:outline-1 {pickerOpen ? 'z-10 w-48 pl-3' : 'w-full pl-7'}" />
                  <Combobox.Trigger aria-label={vault.t(I18N_KEYS.PasswordImportSearchSources)} class="absolute inset-y-0 right-0 z-10 grid w-6 place-items-center"><ChevronDown class="size-4" /></Combobox.Trigger>
                </div>
                <Combobox.Portal>
                  <Combobox.Content sideOffset={4} align="end" class="z-50 max-h-40 w-48 overflow-y-auto overscroll-contain border border-border bg-popover p-1 text-popover-foreground shadow-md">
                    {#each matches as source (source.id)}
                      <Combobox.Item value={source.id} label={vault.t(source.title)} data-testid={`import-source-option-${source.id}`}
                        class="flex min-h-8 cursor-pointer items-center justify-between gap-2 px-2 text-sm data-highlighted:bg-muted">
                        {vault.t(source.title)}
                        {#if source.id === provider}<Check class="size-3.5" aria-hidden="true" />{/if}
                      </Combobox.Item>
                    {:else}
                      <p role="status" class="px-2 py-3 text-sm text-muted-foreground">{vault.t(I18N_KEYS.PasswordImportNoSources)}</p>
                    {/each}
                  </Combobox.Content>
                </Combobox.Portal>
              </Combobox.Root>
              {/if}
              </div>
              <h3 class="mt-4 font-mono text-xs font-semibold uppercase tracking-widest text-muted-foreground">02 {vault.t(I18N_KEYS.PasswordImportFile)}</h3>
            {/if}
          </div>
          <div class="grid gap-2">
            {#if selected.id !== 'codes'}
              {#if provider === 'onepassword'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.OnePassword}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportOnePassword}
                />
              {:else if provider === 'bitwarden'}
                <BitwardenImportPanel
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportBitwarden}
                />
              {:else if provider === 'dashlane'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.Dashlane}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportDashlane}
                />
              {:else if provider === 'keeper'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.Keeper}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportKeeper}
                />
              {:else if provider === 'keepassxc'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.KeePassXc}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportKeePassXc}
                />
              {:else if provider === 'lastpass'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.LastPass}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportLastPass}
                />
              {:else if provider === 'proton-pass'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.ProtonPass}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportProtonPass}
                />
              {:else if provider === 'apple-passwords'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.ApplePasswords}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportApplePasswords}
                />
              {:else if provider === 'chrome-passwords'}
                <PasswordManagerImportPanel
                  {...PASSWORD_IMPORT_PRESETS.ChromePasswords}
                  {vault}
                  {isSaving}
                  embedded
                  onImport={onImportChromePasswords}
                />
              {/if}
            {:else if selected.id === 'codes'}
              <GoogleAuthenticatorImportPanel
                                {vault}
                                {isSaving}
                                embedded
                                onImport={onImportGoogleAuthenticator}
                              />
            {/if}
          </div>
        {/if}
      </div>
    </ManageSection>
  {/if}
</div>
