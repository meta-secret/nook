<script lang="ts">
  import { Input, type InputEditEvent, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import GuidedCloudInventory from './provider-vaults/GuidedCloudInventory.svelte'
  import { untrack } from 'svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Cloud, ExternalLink, RefreshCw, ShieldCheck } from '@lucide/svelte'
  import { github_provider_draft, type ProviderDraft } from '$app-wasm'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import SetupWizardStep from '$lib/components/SetupWizardStep.svelte'
  import { DEFAULT_GITHUB_REPO } from '$lib/auth/providers'
  import { cn } from '$lib/utils'
  import type { VaultState } from '$lib/vault.svelte'
  import type { GithubProviderDraft } from '$lib/vault/provider-draft-reads'
  import { GithubDraftText } from '$lib/components/github-provider-setup-state'

  let {
    cloudSetup = false,
    cloudVaultName = '',
    inventoryBusy = $bindable(false),
    vault,
    draft,
    isVerifying,
    isInitializing,
    onCancelSetup,
    onConnect,
  }: {
    inventoryBusy?: boolean
    cloudVaultName?: string
    cloudSetup?: boolean
    vault: VaultState
    /** The staged GitHub draft this form edits. */
    draft: GithubProviderDraft
    isVerifying: boolean
    isInitializing: boolean
    onCancelSetup?: () => void
    onConnect: () => void | Promise<void>
  } = $props()

  const uid = $props.id()

  // The form owns its text, because Rust trims the draft it stages. It
  // takes the draft's text again when another owner replaced the draft: a
  // lock or a cancel clears the typed token.
  let stagedDraft: ProviderDraft = untrack(() => draft)
  let tokenText = $state(untrack(() => GithubDraftText.token(draft)))
  let repositoryText = $state(untrack(() => GithubDraftText.repository(draft)))
  $effect.pre(() => {
    const current = draft
    if (current === stagedDraft) return
    stagedDraft = current
    tokenText = GithubDraftText.token(current)
    repositoryText = GithubDraftText.repository(current)
  })

  function stageForm() {
    const form: Parameters<typeof github_provider_draft>[0] = {
      token: tokenText,
      repository: repositoryText,
    }
    const next = github_provider_draft(form)
    stagedDraft = next
    vault.stageProviderDraft(next)
  }

  const githubPatUrl =
    'https://github.com/settings/tokens/new?scopes=repo&description=nook'

  const fieldClass =
    'flex h-9 w-full rounded-[var(--button-radius-compact)] border border-border bg-background px-3 py-2 text-sm text-foreground placeholder:text-muted-foreground/50 focus:outline-hidden focus:ring-2 focus:ring-ring'
  const githubTokenButtonVariant: Parameters<typeof buttonVariants>[0] = {
    variant: 'default',
    size: 'sm',
  }
  const githubTokenButtonClass = cn(
    buttonVariants(githubTokenButtonVariant),
    'w-full sm:w-auto',
  )

  const githubCredentialsReady = $derived(GithubDraftText.tokenEntered(draft))

  let inspecting = $state(false)
  let connectionStepOpen = $state(true)
  let syncStepOpen = $state(false)

  $effect(() => {
    if (githubCredentialsReady) {
      connectionStepOpen = false
      syncStepOpen = true
    }
  })
</script>

<div class="space-y-4" data-testid="github-token-setup" hidden={inspecting}>
  {#if !cloudSetup && onCancelSetup}
    <div class="provider-setup-heading flex items-center gap-2 text-sm">
      <Cloud class="size-4 shrink-0 text-muted-foreground" />
      <span class="font-medium text-foreground"
        >{vault.t(I18N_KEYS.ProviderPickerGithub)}</span
      >
      <Button
        variant="muted-link"
        class="ml-auto"
        data-testid="cancel-provider-setup"
        onclick={onCancelSetup}
      >
        {vault.t(I18N_KEYS.ProviderSetupChangeProvider)}
      </Button>
    </div>
  {/if}

  <div class="space-y-3">
    <SetupWizardStep
      plain={cloudSetup}
      stepNumber={1}
      title={vault.t(I18N_KEYS.LoginWizardConnectionStep)}
      subtitle={vault.t(I18N_KEYS.ProviderSetupGithubConnectionSubtitle)}
      bind:open={connectionStepOpen}
      testId="github-setup-connection-step"
    >
      <p class="text-sm text-foreground text-pretty">
        {vault.t(I18N_KEYS.ProviderSetupGithubPatDesc)}
      </p>

      <a
        href={githubPatUrl}
        target="_blank"
        rel="noopener noreferrer"
        data-testid="github-new-token-btn"
        class={cloudSetup ? 'device-setup-secondary' : githubTokenButtonClass}
      >
        {vault.t(I18N_KEYS.ProviderSetupCreateTokenGithub)}
        <ExternalLink class="size-3.5" />
      </a>

      <div class="space-y-4">
        <div class="space-y-1.5">
          <Label
            variant="caption"
            for="{uid}-github-repo"
          >
            {vault.t(I18N_KEYS.ProviderSetupRepoName)}
          </Label>
          <Input
            variant="setup"
            id="{uid}-github-repo"
            type="text"
            ownership={InputOwnership.Controlled}
            value={repositoryText}
            oninput={(event: InputEditEvent) => {
              repositoryText = event.currentTarget.value
              stageForm()
            }}
            placeholder={DEFAULT_GITHUB_REPO}
            autocomplete="off"
            spellcheck="false"
            data-testid="github-repo-input"
            class={fieldClass}
          />
          {#if !cloudSetup}<p
              class="text-[11px] text-muted-foreground text-pretty"
            >
              {vault.t(I18N_KEYS.ProviderSetupEventLogDesc)}
            </p>{/if}
        </div>

        <div class="space-y-1.5">
          <Label
            variant="caption"
            for="{uid}-github-pat"
          >
            {vault.t(I18N_KEYS.ProviderSetupPatLabel)}
          </Label>
          <Input
            variant="setup"
            id="{uid}-github-pat"
            type="password"
            ownership={InputOwnership.Controlled}
            value={tokenText}
            oninput={(event: InputEditEvent) => {
              tokenText = event.currentTarget.value
              stageForm()
            }}
            placeholder="ghp_xxxxxxxxxxxx"
            autocomplete="off"
            data-testid="github-pat-input"
            class={fieldClass}
          />
          <p class="text-[11px] text-muted-foreground text-pretty">
            {(() => {
              const translationRequest: Parameters<typeof vault.t>[0] = {
                key: I18N_KEYS.ProviderSetupStoredLocallyDesc,
                replacements: {
                  repo: GithubDraftText.repository(draft),
                },
              }
              return vault.t(translationRequest)
            })()}
          </p>
        </div>
      </div>
    </SetupWizardStep>

    <SetupWizardStep
      plain={cloudSetup}
      stepNumber={2}
      title={vault.t(
        cloudSetup
          ? I18N_KEYS.CloudInventoryRead
          : I18N_KEYS.AuthStorageConnectAndSync,
      )}
      subtitle={githubCredentialsReady
        ? vault.t(I18N_KEYS.ProviderSetupGoogleSyncSubtitle)
        : vault.t(I18N_KEYS.LoginWizardAvailableAfterConnect)}
      disabled={!githubCredentialsReady}
      bind:open={syncStepOpen}
      testId="github-setup-sync-step"
    >
      {#if !cloudSetup}<p class="text-sm text-muted-foreground text-pretty">
          {vault.t(I18N_KEYS.AuthStorageSyncSetupDesc)}
        </p>{/if}

      <div class="flex flex-col gap-2 sm:flex-row sm:justify-end">
        <Button
          type="button"
          class="device-setup-primary sm:min-w-[180px]"
          data-testid={cloudSetup
            ? 'guided-inventory-read'
            : 'connect-provider-btn'}
          disabled={!githubCredentialsReady || isVerifying || isInitializing}
          onclick={() => {
            if (cloudSetup) inspecting = true
            else void onConnect()
          }}
        >
          {#if isInitializing}
            <RefreshCw class="size-4 animate-spin" />
            {vault.t(I18N_KEYS.OnboardingLoadingEngine)}
          {:else if isVerifying}
            <RefreshCw class="size-4 animate-spin" />
            {vault.t(I18N_KEYS.AuthStorageSyncConnecting)}
          {:else}
            <ShieldCheck class="size-4" />
            {vault.t(
              cloudSetup
                ? I18N_KEYS.CloudInventoryRead
                : I18N_KEYS.AuthStorageConnectAndSync,
            )}
          {/if}
        </Button>
      </div>
    </SetupWizardStep>
  </div>
</div>
{#if inspecting}
  <GuidedCloudInventory
    {vault}
    vaultName={cloudVaultName}
    bind:inventoryBusy
    {draft}
    busy={isVerifying || isInitializing}
    onBackup={onConnect}
    onEdit={() => (inspecting = false)}
  />
{/if}
