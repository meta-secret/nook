<script lang="ts">
  import { untrack } from 'svelte'
  import { GithubDraftText } from '$lib/components/github-provider-setup-state'
  import { focusHeadingOnEntry } from '$lib/components/login/focus-after-render'
  import { RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    GuidedCloudInventory,
    type GuidedInventoryRead,
    type GuidedInventoryAction,
  } from '$lib/vault/guided-cloud-inventory'
  import {
    IdentityJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/identity-join-wait'
  import {
    identityChoices,
    type IdentityChoicesRequest,
    type PlannedDecision,
  } from './identity-plan.svelte'
  import { SetupRecoveryKind, type SetupRecovery } from './setup-identity-offer'
  import SetupIdentityList from './SetupIdentityList.svelte'
  import IdentityJoinKeyGate from './IdentityJoinKeyGate.svelte'
  import KeyringRecoveryWords from './KeyringRecoveryWords.svelte'
  import GuidedInventoryVaults from './GuidedInventoryVaults.svelte'

  type ProviderDraft = ConstructorParameters<typeof GuidedCloudInventory>[1]
  type ProviderIdentityChoice = PlannedDecision['choice']
  type ProviderVaultSummary = ProviderIdentityChoice['vaults'][number]
  type IdentityDecision = PlannedDecision['decision']

  let {
    vault,
    draft,
    vaultName = '',
    inventoryBusy = $bindable(false),
    busy,
    onBackup,
    onEdit,
  }: {
    vault: VaultState
    draft: ProviderDraft
    vaultName?: string
    inventoryBusy?: boolean
    busy: boolean
    onBackup: () => Promise<void> | void
    onEdit?: () => void
  } = $props()

  const source = $derived(new GuidedCloudInventory(vault, draft))
  let result = $state.raw<GuidedInventoryRead | false>(false)
  let checks = $state.raw<IdentityChoicesRequest['checks']>([])
  let failure = $state('')
  let working = $state('')
  let generation = 0
  const waiting = $derived(
    vault.identityJoin.kind !== IdentityJoinWaitKind.Idle ||
      vault.keyringRecovery.kind !== KeyringRecoveryKind.None,
  )
  const disabled = $derived(
    busy || inventoryBusy || Boolean(working) || waiting,
  )
  const backupLabel = $derived.by(() => {
    const name = vaultName.trim()
    if (!name) return vault.t(I18N_KEYS.CloudInventoryBackup)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.CloudInventoryBackupNamed,
      replacements: { vault: name },
    }
    return vault.t(request)
  })
  const locationName = $derived.by(() => {
    if (draft.type === 'github') return GithubDraftText.repository(draft)
    if (draft.type !== 's3' || draft.state !== 'ready') return ''
    return draft.keyPrefix.state === 'prefix'
      ? draft.bucket + '/' + draft.keyPrefix.value
      : draft.bucket
  })
  const newShare = $derived(
    result &&
      result.kind === 'unaddressed' &&
      draft.type === 'oauth-file' &&
      draft.preset === 'icloud',
  )
  const choices = $derived.by(() => {
    if (!result || result.kind !== 'loaded') return false
    const request: IdentityChoicesRequest = {
      ...result.listing,
      checks,
      authenticated: vault.identityInUse,
    }
    return identityChoices(request)
  })

  async function read(reader: GuidedCloudInventory): Promise<void> {
    const version = ++generation
    result = false
    checks = []
    failure = ''
    working = ''
    const next = await reader.read()
    if (version === generation && reader === source) result = next
  }

  $effect(() => {
    const current = source
    untrack(() => void read(current))
    return () => {
      generation++
      current.close()
      inventoryBusy = false
    }
  })

  type InventoryOperation = {
    id: string
    invalidateOnFailure?: boolean
    run: () => Promise<GuidedInventoryAction>
  }
  async function act({
    id,
    run,
    invalidateOnFailure,
  }: InventoryOperation): Promise<void> {
    if (disabled) return
    const version = generation
    const reader = source
    working = id
    inventoryBusy = true
    failure = ''
    try {
      const outcome = await run()
      if (version !== generation || reader !== source) return
      if (outcome.kind === 'failed') {
        if (invalidateOnFailure) result = outcome
        else failure = outcome.failure
      } else if (outcome.kind === 'refresh') await read(reader)
    } finally {
      if (version === generation) working = ''
      if (reader === source) inventoryBusy = false
    }
  }

  function decide({ choice, decision }: PlannedDecision): Promise<void> {
    const operation: InventoryOperation = {
      id: choice.identity.identityId,
      run: () => source.act(choice, decision),
    }
    return act(operation)
  }

  function continueWith(choice: ProviderIdentityChoice): Promise<void> {
    if (choice.setup.kind !== 'continue') return Promise.resolve()
    const picked: PlannedDecision = { choice, decision: choice.setup.decision }
    return decide(picked)
  }

  function decision(
    decision: IdentityDecision,
  ): (choice: ProviderIdentityChoice) => Promise<void> {
    return (choice) => {
      const picked: PlannedDecision = { choice, decision }
      return decide(picked)
    }
  }
  function createRepository(): void {
    if (!result || result.kind !== 'repositoryUnavailable') return
    const operation: InventoryOperation = {
      id: 'repository',
      invalidateOnFailure: true,
      run: () => source.createRepository(),
    }
    void act(operation)
  }
  async function check(choice: ProviderIdentityChoice): Promise<void> {
    if (disabled) return
    const version = generation
    const reader = source
    working = choice.identity.identityId
    inventoryBusy = true
    failure = ''
    try {
      const checked = await source.check(choice)
      if (version !== generation) return
      if (checked.isErr()) failure = checked.error
      else checks = [checked.value]
    } finally {
      if (version === generation) working = ''
      if (reader === source) inventoryBusy = false
    }
  }
  function openVault(row: ProviderVaultSummary): void {
    const operation: InventoryOperation = {
      id: row.storeId,
      run: () => source.open(row),
    }
    void act(operation)
  }
  const recovery: SetupRecovery = {
    kind: SetupRecoveryKind.Offered,
    onRecover: (choice) => {
      void decision('recoverWithPassphrase')(choice)
    },
  }
</script>

{#snippet reveal(choice: ProviderIdentityChoice)}
  {#if choice.passkey_check === 'Available'}
    <button
      class="device-setup-secondary"
      type="button"
      {disabled}
      data-testid="inventory-check-access"
      onclick={() => void check(choice)}
    >
      {vault.t(I18N_KEYS.FirstRunShowBackupDetails)}
    </button>
  {/if}
{/snippet}
{#snippet details(choice: ProviderIdentityChoice)}
  <GuidedInventoryVaults
    {vault}
    {choice}
    {disabled}
    canOpen={(row: ProviderVaultSummary) => source.canOpen(row)}
    onOpen={openVault}
  />
{/snippet}
<section
  class="guided-cloud-inventory grid min-w-0 gap-3"
  data-testid="guided-cloud-inventory"
  aria-labelledby="guided-inventory-title"
>
  <div class="flex min-w-0 items-center justify-between gap-2">
    <h3
      {@attach focusHeadingOnEntry}
      id="guided-inventory-title"
      data-testid="guided-inventory-title"
      class="font-semibold"
      tabindex="-1"
    >
      {vault.t(I18N_KEYS.CloudInventoryTitle)}
    </h3>
    {#if result && result.kind !== 'unaddressed' && !waiting}
      <button
        type="button"
        class="device-setup-secondary"
        data-testid="guided-inventory-refresh"
        {disabled}
        aria-label={vault.t(I18N_KEYS.StatusBarRefresh)}
        onclick={() => void read(source)}
      >
        <RefreshCw size={16} aria-hidden="true" />
      </button>
    {/if}
  </div>
  {#if locationName}
    <p
      class="break-all text-sm text-muted-foreground"
      data-testid="guided-inventory-location"
    >
      {locationName}
    </p>
  {/if}
  {#if vault.keyringRecovery.kind === KeyringRecoveryKind.Words}
    {@const join = vault.keyringRecovery.join}
    <KeyringRecoveryWords
      {vault}
      {join}
      connect={() => source.finishRecovery(join.identityId)}
    />
  {:else if !result}
    <p role="status" data-testid="guided-inventory-loading">
      {vault.t(I18N_KEYS.CloudInventoryLoading)}
    </p>
  {:else if result.kind === 'failed' || (choices && choices.isErr())}
    <p
      class="text-destructive"
      role="alert"
      data-testid="guided-inventory-error"
    >
      {result.kind === 'failed'
        ? result.failure
        : vault.t(I18N_KEYS.CloudInventoryFailed)}
    </p>
  {:else if result.kind === 'repositoryUnavailable' && draft.type === 'github'}
    <p role="status" data-testid="guided-inventory-repository-unavailable">
      {vault.t(I18N_KEYS.CloudInventoryRepositoryUnavailable)}
    </p>
    <button
      type="button"
      class="device-setup-primary"
      data-testid="guided-inventory-create-repository"
      {disabled}
      onclick={createRepository}
    >
      {vault.t(I18N_KEYS.CloudInventoryCreateRepository)}
    </button>
  {:else if newShare}
    <p role="status" data-testid="guided-inventory-unaddressed">
      {vault.t(I18N_KEYS.CloudInventoryIcloudScope)}
    </p>
  {:else if choices && choices.isOk()}
    {#if choices.value.length}
      <SetupIdentityList
        {vault}
        choices={choices.value}
        {working}
        {disabled}
        compact={{ reveal, details }}
        {recovery}
        onContinue={continueWith}
        onAskToJoin={decision('askToJoin')}
        onCheck={decision('finishJoining')}
      />
    {:else}
      <p role="status" data-testid="guided-inventory-empty">
        {vault.t(I18N_KEYS.CloudInventoryEmpty)}
      </p>
    {/if}
  {/if}
  {#if failure}<p
      role="alert"
      class="text-destructive"
      data-testid="guided-inventory-action-error"
    >
      {failure}
    </p>{/if}
  <IdentityJoinKeyGate {vault} onRequested={() => read(source)} />
  {#if !waiting && result && (newShare || (choices && choices.isOk()))}
    <button
      type="button"
      class="device-setup-primary"
      data-testid="guided-inventory-backup"
      {disabled}
      onclick={() => void onBackup()}>{backupLabel}</button
    >
  {/if}
  {#if onEdit && !waiting}<button
      type="button"
      class="device-setup-secondary"
      data-testid="guided-inventory-edit"
      {disabled}
      onclick={onEdit}>{vault.t(I18N_KEYS.CloudInventoryLocation)}</button
    >{/if}
</section>

<style>
  .guided-cloud-inventory :global(button) {
    min-height: 44px;
    white-space: normal;
  }
</style>
