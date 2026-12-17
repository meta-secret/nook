<!-- Sync was chosen: select a provider, then a keyring in its storage. -->
<script lang="ts">
  import { tick, untrack } from 'svelte'
  import { Archive, ArrowRight, Plus, RefreshCw } from '@lucide/svelte'
  import GoogleDriveMark from '$lib/components/provider-marks/GoogleDriveMark.svelte'
  import {
    provider_draft_label,
    s3_provider_draft,
    staged_s3_provider_detail,
    type ProviderKeyringChoice,
    type S3Connection,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import {
    DraftDriveSignInKind,
    ProviderDraftReads,
  } from '$lib/vault/provider-draft-reads'
  import {
    BrowserOAuthProvider,
    resolveCurrentOAuthOriginSupport,
  } from '$lib/auth/oauth-origin'
  import SetupKeyringList from '$lib/components/provider-vaults/SetupKeyringList.svelte'
  import NewKeyringOption from '$lib/components/provider-vaults/NewKeyringOption.svelte'
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import {
    SetupRecoveryKind,
    type SetupRecovery,
  } from '$lib/components/provider-vaults/setup-keyring-offer'
  import S3ConnectionPanel from '$lib/components/S3ConnectionPanel.svelte'
  import type { ListedVaults } from '$lib/components/provider-vaults/drive-vault-inventory'
  import {
    keyringChoices,
    type KeyringChoicesRequest,
  } from '$lib/components/provider-vaults/keyring-plan.svelte'
  import FirstRunMilestone from './FirstRunMilestone.svelte'
  import FirstRunBackLink from './FirstRunBackLink.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    FirstRunActions,
    FirstRunConnectionKind,
    FirstRunKeyringAction,
    FirstRunInventoryKind,
    FirstRunS3LocationKind,
    type FirstRunKeyringChoice,
    type FirstRunKeyringRun,
    type FirstRunInventory,
    type FirstRunProviderSource,
  } from '$lib/vault/first-run'
  import { VaultOAuthActions } from '$lib/vault/oauth'
  import {
    FirstRunPlace,
    FirstRunStage,
    FirstRunSyncSource,
  } from '$lib/vault/state/ui.svelte'

  const header = WelcomeHeader.current()
  let { vault }: { vault: VaultState } = $props()

  const actions = $derived(new FirstRunActions(vault))
  let inventory = $state.raw<FirstRunInventory>({
    kind: FirstRunInventoryKind.Loading,
  })
  /** The keyring an action runs for; empty while none runs. */
  let working = $state('')
  /** The S3 form's Connect runs: the location lists before it is staged. */
  let s3Connecting = $state(false)
  /** Why the S3 location did not list, said on the form; empty if it did. */
  let s3Error = $state('')

  // Google Drive is the provider setup offers; it is staged once, here,
  // unless S3 already is (Back from naming keeps it).
  untrack(() => actions.stageOnEntry())

  /** The signed-in Drive account the step names. */
  const driveSignIn = $derived(
    ProviderDraftReads.driveSignIn(vault.providerDraft),
  )
  const syncSource = $derived(actions.syncSource())
  /** Where the keyrings are read from: the staged S3 location, or the
   * signed-in Google account, once the picked provider can list. */
  const connection = $derived(actions.connection())
  const s3Location = $derived(FirstRunActions.s3Location(connection))
  const onS3 = $derived(s3Location.kind === FirstRunS3LocationKind.Shown)
  const connected = $derived(
    connection.kind === FirstRunConnectionKind.Connected,
  )
  const originSupport = resolveCurrentOAuthOriginSupport(
    BrowserOAuthProvider.GoogleDrive,
  )
  const busy = $derived(working !== '' || vault.isVerifying || s3Connecting)

  /** A new sign-in can replace a pending read even on the same provider. */
  async function load(listing: FirstRunProviderSource): Promise<void> {
    const draft = vault.providerDraft
    const pending: FirstRunInventory = { kind: FirstRunInventoryKind.Loading }
    inventory = pending
    const read = await actions.listVaults(listing)
    switch (inventory === pending && draft === vault.providerDraft) {
      case true:
        inventory = read
        return
      case false:
        return
    }
  }

  $effect(() => {
    // Only a new sign-in reads the folder again.
    const current = connection
    if (
      current.kind === FirstRunConnectionKind.Connected &&
      current.source.kind === 'googleDrive'
    ) {
      const listing = current.source
      untrack(() => void load(listing))
    }
  })

  // Back from naming or a join keeps the S3 location: read it again.
  untrack(() => {
    const current = actions.connection()
    if (
      current.kind === FirstRunConnectionKind.Connected &&
      current.source.kind === 's3'
    )
      void load(current.source)
  })

  function choicesFor(listing: ListedVaults) {
    const request: KeyringChoicesRequest = {
      vaults: listing.vaults,
      keyrings: listing.keyrings,
      checks: [],
      authenticated: false,
    }
    return keyringChoices(request)
  }

  /** The handler of one action: it runs for the keyring picked, then the
   * folder is read again while setup stays on this step. */
  function act(
    action: FirstRunKeyringAction,
  ): (choice: ProviderKeyringChoice) => Promise<void> {
    return async (choice) => {
      // Keyrings list only from a connected provider.
      const current = connection
      switch (current.kind) {
        case FirstRunConnectionKind.NotConnected:
          return
        case FirstRunConnectionKind.Connected:
          break
      }
      working = choice.keyring.keyringId
      try {
        const run: FirstRunKeyringRun = {
          choice,
          source: { kind: 'remote', source: current.source },
          action,
        }
        await actions.runOn(run)
      } finally {
        working = ''
      }
      switch (vault.firstRun) {
        case FirstRunStage.Sync:
          break
        case FirstRunStage.Welcome:
        case FirstRunStage.Off:
        case FirstRunStage.Protect:
        case FirstRunStage.Storage:
        case FirstRunStage.Discover:
        case FirstRunStage.LocalVault:
        case FirstRunStage.Name:
        case FirstRunStage.Vault:
        case FirstRunStage.Joining:
        case FirstRunStage.Connect:
          return
      }
      // A replacement sign-in owns its own read.
      switch (connection) {
        case current:
          return load(current.source)
      }
    }
  }

  /** A keyring with recovery passphrases can be joined with one: setup
   * moves to the recover step for it. */
  const recovery: SetupRecovery = {
    kind: SetupRecoveryKind.Offered,
    onRecover: (choice) => {
      const current = actions.connection()
      if (current.kind !== FirstRunConnectionKind.Connected) return
      const keyring: FirstRunKeyringChoice = {
        choice,
        source: { kind: 'remote', source: current.source },
      }
      actions.recover(keyring)
    },
  }

  /** S3 is staged once its location lists; a refused key or a failed
   * listing stays on the form, said there. */
  async function connectS3(configuration: S3Connection): Promise<void> {
    s3Error = ''
    s3Connecting = true
    try {
      const location: FirstRunProviderSource = { kind: 's3', configuration }
      const read = await actions.listVaults(location)
      switch (read.kind) {
        case FirstRunInventoryKind.Loaded:
          vault.stageProviderDraft(s3_provider_draft(configuration))
          inventory = read
          return
        case FirstRunInventoryKind.Failed:
          s3Error = vault.t(read.failure)
          return
      }
    } finally {
      s3Connecting = false
    }
  }

  /** Back to Google Drive: the S3 draft and its secret go, and focus
   * returns to the S3 row. */
  async function changeProvider(): Promise<void> {
    s3Error = ''
    actions.beginGoogleDrive()
    await tick()
    const row = document.getElementById('first-run-s3-option')
    if (row instanceof HTMLButtonElement) row.focus()
  }

  function leave(): void {
    vault.cancelProviderSetup()
    vault.firstRun = FirstRunStage.Storage
  }
</script>

{#snippet syncError(message: string)}
  <p
    class="text-xs text-destructive"
    role="alert"
    data-testid="first-run-sync-error"
  >
    {message}
  </p>
{/snippet}

<section
  class="setup-page mx-auto flex w-full max-w-md flex-col gap-5 py-4 sm:py-10"
  {@attach header?.attach}
  data-testid="first-run-sync-step"
>
  <FirstRunBackLink
    {vault}
    testId="first-run-sync-back"
    disabled={busy}
    onBack={leave}
  />

  <div class="space-y-2 text-start">
    <h1
      class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
    >
      {vault.t(
        connected
          ? I18N_KEYS.FirstRunSyncChooseTitle
          : I18N_KEYS.FirstRunSyncTitle,
      )}
    </h1>
    <FirstRunMilestone label={vault.t(I18N_KEYS.FirstRunSyncSelected)} />
    <p class="text-base text-pretty text-muted-foreground">
      {#if connected}
        {vault.t(I18N_KEYS.FirstRunKeyringExplanation)}
        {vault.t(I18N_KEYS.FirstRunSyncChooseBody)}
      {:else}
        {vault.t(I18N_KEYS.FirstRunSyncIntro)}
      {/if}
    </p>
  </div>

  {#if syncSource === FirstRunSyncSource.S3 && !connected}
    <div class="space-y-4" data-testid="first-run-s3-setup">
      <div class="flex items-center gap-2 text-sm">
        <Archive
          class="size-4 shrink-0 text-muted-foreground"
          aria-hidden="true"
        />
        <span class="font-medium text-foreground"
          >{vault.t(I18N_KEYS.ProviderPickerS3)}</span
        >
        <Button
          variant="muted-link"
          class="ml-auto min-h-11 whitespace-normal"
          data-testid="cancel-provider-setup"
          disabled={s3Connecting}
          onclick={() => void changeProvider()}
        >
          {vault.t(I18N_KEYS.ProviderSetupChangeProvider)}
        </Button>
      </div>
      <S3ConnectionPanel
        {vault}
        idPrefix="first-run"
        submitLabel={vault.t(I18N_KEYS.CommonConnect)}
        submitTestId="first-run-s3-connect"
        busy={s3Connecting}
        busyLabel={vault.t(I18N_KEYS.CommonConnecting)}
        error={s3Error}
        onConnect={connectS3}
      />
    </div>
  {:else if !connected}
    <div
      class="grid min-w-0 gap-3 max-sm:mt-auto"
      data-testid="first-run-providers"
    >
      <div class="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 gap-y-2 rounded-[var(--button-radius-compact)] bg-card px-4 py-4 min-[390px]:grid-cols-[auto_minmax(0,1fr)_auto]">
        <span class="text-muted-foreground" aria-hidden="true">
          <GoogleDriveMark class="size-4 grayscale" />
        </span>
        <span class="min-w-0 flex-1 text-sm font-semibold text-foreground">
          {vault.t(I18N_KEYS.ProviderPickerGoogleDrive)}
        </span>
        <Button
          type="button"
          size="sm"
          class="col-span-full min-h-11 whitespace-normal min-[390px]:col-span-1"
          data-testid="first-run-google-sign-in"
          disabled={vault.googleOAuthBusy || !originSupport.supported}
          onclick={() => void new VaultOAuthActions(vault).signInWithGoogle()}
        >
          {#if vault.googleOAuthBusy}
            <RefreshCw class="size-4 animate-spin motion-reduce:animate-none" />
            {vault.t(I18N_KEYS.ProviderSetupGoogleSigningIn)}
          {:else}
            {vault.t(I18N_KEYS.ProviderSetupSignInWithGoogle)}
          {/if}
        </Button>
      </div>
      <Button
        variant="plain"
        id="first-run-s3-option"
        class="flex min-h-14 items-center gap-3 rounded-[var(--button-radius-compact)] bg-card px-4 py-4 text-start hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-60"
        data-testid="first-run-s3-option"
        disabled={vault.googleOAuthBusy}
        onclick={() => actions.beginS3()}
      >
        <span class="text-muted-foreground" aria-hidden="true">
          <Archive class="size-4" />
        </span>
        <span class="min-w-0 flex-1 text-sm font-medium text-foreground">
          {vault.t(I18N_KEYS.ProviderPickerS3)}
        </span>
        <ArrowRight
          class="size-4 shrink-0 text-muted-foreground"
          aria-hidden="true"
        />
      </Button>
    </div>
  {:else}
    {#if s3Location.kind === FirstRunS3LocationKind.Shown}
      {@const label = provider_draft_label(vault.providerDraft)}
      <p
        class="nk-spec flex min-w-0 items-baseline gap-2"
        data-testid="first-run-s3-location"
      >
        <span class="min-w-0 truncate text-foreground" title={label}
          >{label}</span
        >
        <span class="shrink-0 text-muted-foreground"
          >{staged_s3_provider_detail(s3Location.configuration)}</span
        >
      </p>
    {:else}
      <p class="nk-spec" data-testid="first-run-google-account">
        {#if driveSignIn.kind === DraftDriveSignInKind.SignedIn && driveSignIn.access.account.state === 'email'}
          {driveSignIn.access.account.email}
        {/if}
      </p>
    {/if}
    {#if inventory.kind === FirstRunInventoryKind.Loading}
      <p
        class="flex items-center gap-2 text-xs text-muted-foreground"
        role="status"
        data-testid="first-run-keyrings-loading"
      >
        <RefreshCw class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />
        {vault.t(
          onS3
            ? I18N_KEYS.ProviderVaultsLoadingS3
            : I18N_KEYS.ProviderVaultsLoading,
        )}
      </p>
    {:else if inventory.kind === FirstRunInventoryKind.Failed}
      {@render syncError(vault.t(inventory.failure))}
    {:else}
      {@const choices = choicesFor(inventory.listing)}
      {#if choices.isErr()}
        {@render syncError(vault.t(choices.error.translationKey))}
      {:else}
        {@const listed = choices.value}
        {#if listed.length > 0}
          <SetupKeyringList
            {vault}
            choices={listed}
            {working}
            onContinue={act(FirstRunKeyringAction.Continue)}
            onAskToJoin={act(FirstRunKeyringAction.AskToJoin)}
            onCheck={act(FirstRunKeyringAction.CheckJoin)}
            {recovery}
          />
        {:else}
          <p
            class="text-sm text-muted-foreground"
            data-testid="first-run-keyrings-empty"
          >
            {vault.t(
              onS3 ? I18N_KEYS.FirstRunSyncEmptyS3 : I18N_KEYS.FirstRunSyncEmpty,
            )}
          </p>
        {/if}
        {#if onS3 && listed.length === 0}
          <!-- An empty location: creating the keyring is the one thing to do. -->
          <Button
            type="button"
            class="min-h-11 justify-self-start whitespace-normal"
            data-testid="first-run-create-new-keyring"
            disabled={busy}
            onclick={() => actions.nameNew(FirstRunPlace.SyncProvider)}
          >
            <Plus class="size-4" />
            {vault.t(I18N_KEYS.FirstRunSyncCreateTitle)}
          </Button>
        {:else}
          <NewKeyringOption
            title={vault.t(I18N_KEYS.FirstRunSyncCreateTitle)}
            detail={vault.t(
              onS3
                ? I18N_KEYS.FirstRunSyncCreateBodyS3
                : I18N_KEYS.FirstRunSyncCreateBody,
            )}
            testId="first-run-create-new-keyring"
            disabled={busy}
            onCreate={() => actions.nameNew(FirstRunPlace.SyncProvider)}
          />
        {/if}
        {#if onS3 && vault.errorMsg}
          {@render syncError(vault.errorMsg)}
        {/if}
      {/if}
    {/if}
  {/if}
</section>
