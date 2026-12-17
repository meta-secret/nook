<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import type { BackupRestore } from '$lib/vault/first-run'
  import {
    SetupDraftForm,
    type SetupDraftView,
  } from '$lib/components/setup-draft-view'
  import { RefreshCw, ShieldCheck } from '@lucide/svelte'
  import ProviderSetupFields from '$lib/components/ProviderSetupFields.svelte'
  import OAuthProviderSetupWizard from '$lib/components/OAuthProviderSetupWizard.svelte'
  import GitHubProviderSetupWizard from '$lib/components/GitHubProviderSetupWizard.svelte'
  import LocalFolderProviderSetupWizard from '$lib/components/LocalFolderProviderSetupWizard.svelte'
  import S3ProviderSetupWizard from '$lib/components/S3ProviderSetupWizard.svelte'

  let {
    vault,
    setupView,
    isVerifying,
    isInitializing,
    backupRestore,
    backupConnecting = $bindable(false),
    driveRecovery,
    onConnect,
    onCreateEmptyDrive,
  }: {
    vault: VaultState
    setupView: SetupDraftView
    isVerifying: boolean
    isInitializing: boolean
    backupRestore: BackupRestore | false
    backupConnecting: boolean
    driveRecovery: boolean
    onConnect: () => void | Promise<void>
    onCreateEmptyDrive: ((token: string) => Promise<void>) | false
  } = $props()

  function handleFirstConnectSubmit(e: Event) {
    e.preventDefault()
    void onConnect()
  }
</script>

{#if setupView.kind === SetupDraftForm.OAuth}
  <OAuthProviderSetupWizard
    {vault}
    draft={setupView.draft}
    {driveRecovery}
    {backupRestore}
    {isVerifying}
    {isInitializing}
    {onConnect}
    {onCreateEmptyDrive}
  />
{:else if setupView.kind === SetupDraftForm.Github}
  <GitHubProviderSetupWizard
    {vault}
    draft={setupView.draft}
    {isVerifying}
    {isInitializing}
    {onConnect}
  />
{:else if setupView.kind === SetupDraftForm.S3}
  <S3ProviderSetupWizard
    bind:connecting={backupConnecting}
    {vault}
    idPrefix="login"
    {isVerifying}
    {isInitializing}
    {onConnect}
  />
{:else if setupView.kind === SetupDraftForm.LocalFolder}
  <LocalFolderProviderSetupWizard
    bind:folderBusy={backupConnecting}
    {vault}
    folder={setupView.draft}
    idPrefix="login"
    {isVerifying}
    {isInitializing}
    {onConnect}
  />
{:else}
  <form novalidate onsubmit={handleFirstConnectSubmit} class="space-y-4">
    <ProviderSetupFields {vault} />
    <div class="flex flex-col gap-2 sm:flex-row sm:justify-end">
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
          {vault.t(I18N_KEYS.CommonConnecting)}
        {:else}
          <ShieldCheck class="size-4" />
          {vault.t(I18N_KEYS.CommonConnect)}
        {/if}
      </Button>
    </div>
  </form>
{/if}
