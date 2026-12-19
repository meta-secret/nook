<script lang="ts">
  import { VaultWorkspaceActions } from '$lib/vault/ui'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    NookManualProviderSyncState,
    type NookManualProviderSync,
  } from '$app-wasm'
  import {
    Archive,
    ShieldCheck,
    RefreshCw,
    HardDrive,
    Cloud,
    Plus,
    Trash2,
  } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { MediaQuery } from 'svelte/reactivity'
  import { COMPACT_VIEWPORT } from '$lib/extension/installation-environment'
  import InlineConfirmation from './InlineConfirmation.svelte'
  import { focusAfterRender } from './login/focus-after-render'
  import ProviderPicker from '$lib/components/ProviderPicker.svelte'
  import SetupDockBack from './login/SetupDockBack.svelte'
  import ProviderSetupFields from '$lib/components/ProviderSetupFields.svelte'
  import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
  import GitHubProviderSetupWizard from '$lib/components/GitHubProviderSetupWizard.svelte'
  import LocalFolderProviderSetupWizard from '$lib/components/LocalFolderProviderSetupWizard.svelte'
  import S3ProviderSetupWizard from '$lib/components/S3ProviderSetupWizard.svelte'
  import AuthorizedAccountsPanel from '$lib/components/AuthorizedAccountsPanel.svelte'
  import S3ProviderKeys from '$lib/components/S3ProviderKeys.svelte'
  import {
    S3ProviderKeysKind,
    S3ProviderKeysOf,
  } from '$lib/components/s3-provider-keys'
  import ProviderConnectionStatus from '$lib/components/ProviderConnectionStatus.svelte'
  import {
    ProviderSetupName,
    type ProviderSetupNameRequest,
  } from '$lib/components/provider-setup-name'
  import { ProviderConnectionProgress } from '$lib/vault/provider-connection-progress'
  import type { ProviderKind, StorageProvider } from '$lib/auth/providers'
  import {
    localizedProviderStorageDetail,
    localizeProviderLabel,
  } from '$lib/auth/providers'
  import {
    SharedProviderAccountsKind,
    SharedProviderAccountsOf,
  } from '$lib/components/shared-provider-accounts'
  import { SharedJoinerSelections } from '$lib/vault/shared-joiner-selection'
  import { PickerRow } from '$lib/components/provider-picker-state'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    providerCapabilityLabelKey,
    provider_supports_replication,
    ReplicationSupport,
  } from '$lib/vault/architecture-model'
  import { ProviderSyncStatusView } from '$lib/auth/provider-sync-status'
  import {
    ProviderRowGlyph,
    ProviderRowGlyphs,
  } from '$lib/components/provider-row-glyph'
  import {
    SetupDraftForm,
    SetupDraftViews,
  } from '$lib/components/setup-draft-view'
  import {
    LoginSetupKind,
    type LoginSetup,
  } from '$lib/vault/state/provider.svelte'

  let {
    vault,
    syncProviders,
    manualProviderSync,
    isVerifying,
    isInitializing,
    addProviderOpen = false,
    embedded = false,
    hostBack = false,
    cloudSetup = false,
    cloudVaultName = '',
    inventoryBusy = $bindable(false),
    loginSetup,
    onReconnect,
    onSyncProvider,
    onBeginAddProvider,
    onCancelAddProvider,
    onBeginSetup,
    onCancelSetup,
    onRemoveProvider,
  }: {
    vault: VaultState
    syncProviders: StorageProvider[]
    manualProviderSync: NookManualProviderSync
    isVerifying: boolean
    isInitializing: boolean
    addProviderOpen?: boolean
    inventoryBusy?: boolean
    cloudVaultName?: string
    cloudSetup?: boolean
    embedded?: boolean
    /** The host page has its own Back and title while adding (the Sync
     * page): no second Back or heading here. */
    hostBack?: boolean
    loginSetup: LoginSetup
    onReconnect: () => void | Promise<void>
    onSyncProvider?: (id: string) => void | Promise<void>
    onBeginAddProvider?: () => void
    onCancelAddProvider?: () => void
    onBeginSetup: (kind: ProviderKind) => void
    onCancelSetup: () => void
    onRemoveProvider?: (id: string) => void | Promise<void>
  } = $props()

  function providerTitle(provider: StorageProvider): string {
    const labelRequest: Parameters<typeof localizeProviderLabel>[0] = {
      label: provider.label,
      t: vault.t,
    }
    return localizeProviderLabel(labelRequest)
  }

  const compact = new MediaQuery(COMPACT_VIEWPORT)
  const removalId = $props.id()
  let removal = $state.raw<{ id: string; epoch: number } | false>(false)

  function removalMessage(provider: StorageProvider): string {
    const tArgs: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AuthStorageConfirmRemove,
      replacements: {
        label: provider.label,
        signedOutNote: '',
      },
    }
    return vault.t(tArgs)
  }

  function confirmRemoveProvider(provider: StorageProvider): void {
    if (!onRemoveProvider) return
    if (compact.current) {
      removal = { id: provider.id, epoch: vault.sessionEpoch }
      return
    }
    if (confirm(removalMessage(provider))) void onRemoveProvider(provider.id)
  }

  function removeConfirmed(id: string): void {
    if (
      !removal ||
      removal.id !== id ||
      removal.epoch !== vault.sessionEpoch ||
      isVerifying ||
      isInitializing ||
      !compact.current
    )
      return
    removal = false
    void onRemoveProvider?.(id)
  }

  function cancelRemoval(id: string): void {
    removal = false
    void focusAfterRender(removalId + '-' + id)
  }

  $effect(() => {
    if (
      removal &&
      (!compact.current ||
        addingProvider ||
        !syncProviders.some(
          (provider) => removal && provider.id === removal.id,
        ))
    )
      removal = false
  })

  function formatSyncStatus(provider: StorageProvider): string {
    const formatProviderSyncStatusArgs: ConstructorParameters<
      typeof ProviderSyncStatusView
    >[0] = {
      provider,
      locale: vault.locale,
      labels: {
        lastSynced: vault.t(I18N_KEYS.AuthStorageLastSynced),
        notSyncedYet: vault.t(I18N_KEYS.AuthStorageNotSyncedYet),
      },
    }
    return new ProviderSyncStatusView(formatProviderSyncStatusArgs).text
  }

  const connectionProgress = $derived(
    new ProviderConnectionProgress(vault.providerConnectionPhase),
  )
  const showSetup = $derived(loginSetup.kind === LoginSetupKind.Active)
  const addingProvider = $derived(addProviderOpen || showSetup)
  function setupIs(type: ProviderKind['type']): boolean {
    return (
      loginSetup.kind === LoginSetupKind.Active &&
      loginSetup.providerKind.type === type
    )
  }
  const setupProviderName = $derived.by(() => {
    const request: ProviderSetupNameRequest = {
      vault,
      setup: loginSetup,
      localWords: I18N_KEYS.AuthStorageThisDevice,
    }
    return new ProviderSetupName(request).text()
  })
</script>

<div class="w-full animate-in fade-in duration-300 space-y-4">
  {#if addingProvider && hostBack}
    <!-- The host page's title says what is being added. -->
  {:else if addingProvider}
    <div class="grid min-w-0 gap-4">
      {#if syncProviders.length > 0}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="cancel-add-provider-btn"
          onBack={() => (showSetup ? onCancelSetup() : onCancelAddProvider?.())}
        />
      {/if}
      <div class="space-y-1">
        <h2 class="text-base font-semibold text-foreground">
          {#if showSetup}
            {(() => {
              const tArgs2: Parameters<typeof vault.t>[0] = {
                key: I18N_KEYS.AuthStorageConnectToType,
                replacements: { type: setupProviderName },
              }
              return vault.t(tArgs2)
            })()}
          {:else}
            {vault.t(I18N_KEYS.SettingsAddSyncProvider)}
          {/if}
        </h2>
        <p class="text-xs text-muted-foreground text-pretty">
          {#if showSetup}
            {vault.t(I18N_KEYS.AuthStorageSyncSetupDesc)}
          {:else}
            {vault.t(I18N_KEYS.AuthStorageSyncChooseDesc)}
          {/if}
        </p>
      </div>
    </div>
  {:else if !embedded}
    <p class="text-xs text-muted-foreground text-pretty">
      {vault.t(I18N_KEYS.AuthStorageSyncProvidersDesc)}
    </p>
  {/if}

  <div class="space-y-4">
    {#if connectionProgress.active && !cloudSetup}
      <ProviderConnectionStatus {vault} progress={connectionProgress} />
    {/if}
    <form
      novalidate
      hidden={setupIs('s3')}
      onsubmit={(e) => {
        e.preventDefault()
        if (!cloudSetup) void onReconnect()
      }}
      class="space-y-4"
    >
      {#if showSetup}
        {@const setupView = SetupDraftViews.of(vault.providerDraft)}
        {#if setupView.kind === SetupDraftForm.OAuth}
          <OAuthProviderSetupWizard
            {cloudSetup}
            {cloudVaultName}
            bind:inventoryBusy
            {vault}
            draft={setupView.draft}
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onReconnect}
          />
        {:else if setupView.kind === SetupDraftForm.Github}
          <GitHubProviderSetupWizard
            {cloudSetup}
            {cloudVaultName}
            bind:inventoryBusy
            {vault}
            draft={setupView.draft}
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onReconnect}
          />
        {:else if setupView.kind === SetupDraftForm.LocalFolder}
          <LocalFolderProviderSetupWizard
            {vault}
            folder={setupView.draft}
            idPrefix="settings"
            {isVerifying}
            {isInitializing}
            {onCancelSetup}
            onConnect={onReconnect}
          />
        {:else if setupView.kind === SetupDraftForm.ThisBrowser}
          <ProviderSetupFields {vault} {onCancelSetup} />
        {/if}
      {:else if cloudSetup}
        <!-- The guided dock owns in-flight and completed connection states. -->
      {:else if addProviderOpen}
        <ProviderPicker
          {vault}
          onSelect={onBeginSetup}
          localFolder={cloudSetup ? PickerRow.Hidden : PickerRow.Offered}
        />
      {:else}
        <fieldset class="space-y-3">
          {#if syncProviders.length === 0}
            <div
              class="rounded-lg border border-dashed border-border/50 bg-muted/10 px-4 py-4"
              data-testid="sync-providers-empty"
            >
              <div class="flex items-start gap-3">
                <div
                  class="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border/40 bg-background/60 text-muted-foreground"
                >
                  <Cloud class="size-4" />
                </div>
                <p
                  class="min-w-0 self-center text-sm font-medium text-foreground"
                >
                  {vault.t(I18N_KEYS.AuthStorageNoSyncProviders)}
                </p>
              </div>
            </div>
          {:else}
            <!-- Each provider is its own card; what belongs to it (its
                 authorized accounts) sits recessed inside that card. -->
            <ul class="grid gap-3" data-testid="settings-providers-list">
              {#each syncProviders as provider (provider.id)}
                {@const supportsVaultReplication =
                  provider_supports_replication(
                    provider,
                    vault.vaultArchitecture.replication_type,
                  ) === ReplicationSupport.Supported}
                {@const sharedAccounts = SharedProviderAccountsOf.row(provider)}
                {@const s3Keys = S3ProviderKeysOf.row(provider)}
                {@const providerLabel = providerTitle(provider)}
                {@const glyph = ProviderRowGlyphs.of(provider.provider)}
                <li class="nk-panel grid gap-4 p-3 sm:p-4">
                  <div class="flex items-center gap-2">
                    <div
                      class="flex min-w-0 flex-1 items-center gap-3 px-1 py-1"
                      data-testid="settings-provider-{provider.provider.type}"
                    >
                      {#if glyph === ProviderRowGlyph.Cloud}
                        <Cloud class="size-4 shrink-0 text-primary" />
                      {:else if glyph === ProviderRowGlyph.Archive}
                        <Archive class="size-4 shrink-0 text-primary" />
                      {:else}
                        <HardDrive class="size-4 shrink-0 text-primary" />
                      {/if}
                      <span class="min-w-0 flex-1">
                        <!-- A bucket and key prefix can be long: the full
                             label stays readable on hover. -->
                        <span
                          class="block truncate font-medium text-sm"
                          title={providerLabel}
                        >
                          {providerLabel}
                        </span>
                        <span
                          class="block truncate text-xs text-muted-foreground"
                        >
                          {(() => {
                            const localizedProviderStorageDetailRequest: Parameters<
                              typeof localizedProviderStorageDetail
                            >[0] = { provider, t: vault.t }
                            return localizedProviderStorageDetail(
                              localizedProviderStorageDetailRequest,
                            )
                          })()}
                        </span>
                        <span
                          class="block truncate text-[11px] text-muted-foreground"
                          data-testid="sync-status-{provider.id}"
                        >
                          {formatSyncStatus(provider)}
                        </span>
                        <!-- What a provider replicates is said only when this
                             vault cannot use it. -->
                        {#if !supportsVaultReplication}
                          <span
                            class="block text-[11px] text-warning"
                            data-testid="provider-capability-{provider.id}"
                          >
                            {vault.t(providerCapabilityLabelKey(provider))}
                            · {vault.t(
                              I18N_KEYS.ProviderPickerUnsupportedCurrentVault,
                            )}
                          </span>
                        {/if}
                      </span>
                    </div>
                    {#if onSyncProvider}
                      {@const providerSyncing =
                        manualProviderSync.state ===
                          NookManualProviderSyncState.Running &&
                        manualProviderSync.providerId === provider.id}
                      <Button
                        variant="plain"
                        {...!supportsVaultReplication
                          ? {
                              title: vault.t(
                                I18N_KEYS.ProviderPickerUnsupportedCurrentVault,
                              ),
                            }
                          : {}}
                        class="inline-flex shrink-0 items-center gap-1 rounded-md border border-border/60 px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground disabled:opacity-50"
                        data-testid="sync-provider-{provider.id}"
                        disabled={isVerifying ||
                          isInitializing ||
                          !supportsVaultReplication ||
                          manualProviderSync.state ===
                            NookManualProviderSyncState.Running}
                        aria-busy={providerSyncing}
                        onclick={() => void onSyncProvider(provider.id)}
                      >
                        {#if providerSyncing}
                          <RefreshCw class="size-3.5 animate-spin" />
                        {:else}
                          <RefreshCw class="size-3.5" />
                        {/if}
                        {vault.t(I18N_KEYS.AuthStorageSyncNow)}
                      </Button>
                    {/if}
                    {#if onRemoveProvider}
                      <Button
                        variant="plain"
                        class="inline-flex shrink-0 items-center justify-center rounded-md p-2 text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive disabled:opacity-50"
                        aria-label="{vault.t(I18N_KEYS.CommonRemove)} {(() => {
                          const localizeProviderLabelArgs2: Parameters<
                            typeof localizeProviderLabel
                          >[0] = { label: provider.label, t: vault.t }
                          return localizeProviderLabel(
                            localizeProviderLabelArgs2,
                          )
                        })()}"
                        id="{removalId}-{provider.id}"
                        data-testid="remove-provider-{provider.id}"
                        disabled={isVerifying || isInitializing}
                        onclick={() => confirmRemoveProvider(provider)}
                      >
                        <Trash2 class="size-4" />
                      </Button>
                    {/if}
                  </div>
                  {#if onRemoveProvider && compact.current && removal && removal.epoch === vault.sessionEpoch && removal.id === provider.id}
                    <InlineConfirmation
                      message={removalMessage(provider)}
                      cancelLabel={vault.t(I18N_KEYS.CommonCancel)}
                      confirmLabel={vault.t(I18N_KEYS.CommonRemove)}
                      cancelId="remove-provider-cancel-{provider.id}"
                      confirmId="remove-provider-confirm-{provider.id}"
                      disabled={isVerifying || isInitializing}
                      onCancel={() => cancelRemoval(provider.id)}
                      onConfirm={() => removeConfirmed(provider.id)}
                    />
                  {/if}
                  {#if sharedAccounts.kind === SharedProviderAccountsKind.Listed}
                    <div class="mt-3 border-t border-border pt-3">
                      <AuthorizedAccountsPanel
                        {vault}
                        payload={sharedAccounts.payload}
                        shareTitle={providerTitle(provider)}
                        selection={SharedJoinerSelections.NONE}
                      />
                    </div>
                  {/if}
                  {#if s3Keys.kind === S3ProviderKeysKind.Listed}
                    <S3ProviderKeys
                      {vault}
                      {provider}
                      connection={s3Keys.connection}
                      disabled={isVerifying || isInitializing}
                    />
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#if onBeginAddProvider}
            <div class="mt-3">
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid="add-provider-btn"
                onclick={() => onBeginAddProvider?.()}
              >
                <Plus class="size-4" />
                {vault.t(I18N_KEYS.SettingsAddSyncProvider)}
              </Button>
            </div>
          {/if}
          {#if !cloudSetup}
            <!-- Which passkey opens what these providers
                 hold; the check reads only and changes nothing. -->
            <Button
              variant="muted-link"
              class="inline-flex min-h-9 items-center gap-2"
              data-testid="settings-access-check-link"
              onclick={() => new VaultWorkspaceActions(vault).openAccessCheck()}
            >
              <ShieldCheck class="size-3.5" aria-hidden="true" />
              {vault.t(I18N_KEYS.AccessCheckEntryLink)}
            </Button>
          {/if}
        </fieldset>
      {/if}

      {#if showSetup && setupIs('local')}
        <div
          class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-end"
        >
          <Button
            type="submit"
            class="sm:min-w-[180px]"
            data-testid="connect-provider-btn"
          >
            {#if isInitializing}
              <RefreshCw class="size-4 animate-spin" />
              {vault.t(I18N_KEYS.OnboardingLoadingEngine)}
            {:else if isVerifying}
              <RefreshCw class="size-4 animate-spin" />
              {vault.t(I18N_KEYS.AuthStorageSyncConnecting)}
            {:else}
              <ShieldCheck class="size-4" />
              {vault.t(I18N_KEYS.AuthStorageConnectAndSync)}
            {/if}
          </Button>
        </div>
      {/if}
    </form>
    {#if setupIs('s3')}
      <!-- The S3 form is a form of its own, and forms do not nest: it sits
           beside this one, which stays hidden meanwhile. -->
      <S3ProviderSetupWizard
        {cloudSetup}
        {cloudVaultName}
        bind:inventoryBusy
        {vault}
        idPrefix="settings"
        {isVerifying}
        {isInitializing}
        {onCancelSetup}
        onConnect={onReconnect}
      />
    {/if}
  </div>
</div>
