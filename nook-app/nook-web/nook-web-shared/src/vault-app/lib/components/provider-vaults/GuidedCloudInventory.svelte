<script lang="ts">
  import { getContext, hasContext, untrack } from 'svelte'
  import {
    GuidedCloudCreation,
    type CloudCreationChoice,
  } from '../login/guided-cloud-creation'
  import { SetupDraftForm, SetupDraftViews } from '../setup-draft-view'
  import { GithubDraftText } from '$lib/components/github-provider-setup-state'
  import { focusHeadingOnEntry } from '$lib/components/login/focus-after-render'
  import { ArrowRight, Plus, RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    GuidedCloudInventory,
    GuidedInventoryKind,
    type GuidedCloudInventorySource,
    type GuidedInventoryRead,
    type GuidedInventoryAction,
  } from '$lib/vault/guided-cloud-inventory'
  import {
    IdentityJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/identity-join-wait'
  import {
    identityChoices,
    repeatedIdentityNames,
    type IdentityChoicesRequest,
    type PlannedDecision,
  } from './identity-plan.svelte'
  import OptionDivider from './OptionDivider.svelte'
  import GuidedInventoryKeyring from './GuidedInventoryKeyring.svelte'
  import IdentityJoinKeyGate from './IdentityJoinKeyGate.svelte'
  import KeyringRecoveryWords from './KeyringRecoveryWords.svelte'

  type ProviderDraft = GuidedCloudInventorySource['draft']
  type ProviderIdentityChoice = PlannedDecision['choice']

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

  const creation = hasContext(GuidedCloudCreation)
    ? getContext<GuidedCloudCreation>(GuidedCloudCreation)
    : false

  function selectNew(): void {
    if (disabled) return
    if (!discovering) {
      void onBackup()
      return
    }
    const choice: CloudCreationChoice = { draft, prepare: onBackup }
    if (creation) creation.begin(choice)
  }

  const inventorySource: GuidedCloudInventorySource = $derived({ vault, draft })
  const source = $derived(new GuidedCloudInventory(inventorySource))
  const discovering = $derived(source.discovering)
  let result = $state.raw<GuidedInventoryRead | false>(false)
  let checks = $state.raw<IdentityChoicesRequest['checks']>([])
  let failure = $state('')
  let connectionPending = $state(false)
  let working = $state('')
  let generation = 0
  const waiting = $derived(
    vault.identityJoin.kind !== IdentityJoinWaitKind.Idle ||
      vault.keyringRecovery.kind !== KeyringRecoveryKind.None,
  )
  const disabled = $derived(
    busy || inventoryBusy || Boolean(working) || waiting,
  )
  const setupView = $derived(SetupDraftViews.of(draft))
  const locationName = $derived.by(() => {
    if (setupView.kind === SetupDraftForm.Github)
      return GithubDraftText.repository(setupView.draft)
    if (draft.type !== 's3' || draft.state !== 'ready') return ''
    return draft.keyPrefix.state === 'prefix'
      ? draft.bucket + '/' + draft.keyPrefix.value
      : draft.bucket
  })
  const newShare = $derived(
    result &&
      result.kind === GuidedInventoryKind.Unaddressed &&
      draft.type === 'oauth-file' &&
      draft.preset === 'icloud',
  )
  const choices = $derived.by(() => {
    if (!result || result.kind !== GuidedInventoryKind.Loaded) return false
    const request: IdentityChoicesRequest = {
      ...result.listing,
      checks,
      authenticated: source.identityInUse,
    }
    return identityChoices(request)
  })

  const listed = $derived(choices && choices.isOk() ? choices.value : [])
  // A provider may briefly return its pre-request listing. Keep this key
  // available for approval until the request resolves or the source changes.
  let requestedId = $state('')
  const pendingRequest = $derived(
    discovering &&
      (listed.some((choice) => choice.setup.kind === 'waiting') ||
        (Boolean(requestedId) &&
          !listed.some(
            (choice) =>
              choice.identity.identityId === requestedId &&
              (choice.standing.kind === 'joinDenied' ||
                choice.setup.kind === 'continue'),
          ))),
  )
  function justRequested(choice: ProviderIdentityChoice): boolean {
    return (
      pendingRequest &&
      requestedId === choice.identity.identityId &&
      choice.setup.kind === 'requestToJoin' &&
      choice.standing.kind !== 'joinDenied'
    )
  }

  const localKeyring = $derived.by(() => {
    if (discovering) return 'new'
    const active = vault.identityControl.snapshot
    if (!active || active.standing !== 'member') return 'local'
    if (!result || result.kind !== GuidedInventoryKind.Loaded) return 'local'
    // Both a legacy vault and an empty control-log directory can name the
    // keyring. Only a log Rust actually read confirms it already exists here.
    const matches = [
      ...result.listing.identities,
      ...result.listing.vaults,
    ].filter(({ identity }) => identity.identityId === active.identityId)
    if (matches.some(({ identity }) => identity.log.state === 'read'))
      return 'existing'
    return matches.length ? 'referenced' : 'local'
  })
  const creatingKeyring = $derived(!newShare && localKeyring === 'new')
  const localActionLabel = $derived.by(() => {
    if (newShare) return vault.t(I18N_KEYS.CloudInventoryCreateIcloudShare)
    switch (localKeyring) {
      case 'new':
        return vault.t(I18N_KEYS.CloudInventorySetUpKeyring)
      case 'existing': {
        const name = vaultName.trim()
        if (!name) return vault.t(I18N_KEYS.CloudInventorySyncKeyring)
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.CloudInventorySyncKeyringNamed,
          replacements: { vault: name },
        }
        return vault.t(request)
      }
      case 'referenced':
        return vault.t(I18N_KEYS.CloudInventoryConnectKeyring)
      case 'local':
        return vault.t(I18N_KEYS.CloudInventoryConnectLocal)
    }
  })
  const localContext = $derived.by(() => {
    if (
      !vaultName.trim() ||
      creatingKeyring ||
      (!newShare && localKeyring === 'existing')
    )
      return ''
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.CloudInventoryLocalVault,
      replacements: { vault: vaultName.trim() },
    }
    return vault.t(request)
  })

  const repeatedNames = $derived(
    repeatedIdentityNames(choices && choices.isOk() ? choices.value : []),
  )

  async function read(reader: GuidedCloudInventory): Promise<void> {
    const version = ++generation
    result = false
    connectionPending = false
    checks = []
    failure = ''
    working = ''
    const next = await reader.read()
    if (version === generation && reader === source) result = next
  }

  $effect(() => {
    const current = source
    requestedId = ''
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
    requesting?: boolean
    run: () => Promise<GuidedInventoryAction>
  }
  async function act({
    id,
    run,
    invalidateOnFailure,
    requesting,
  }: InventoryOperation): Promise<boolean> {
    if (disabled) return false
    const version = generation
    const reader = source
    working = id
    inventoryBusy = true
    failure = ''
    try {
      const outcome = await run()
      if (version !== generation || reader !== source) return false
      if (outcome.kind === GuidedInventoryKind.ConnectionFailed) {
        connectionPending = true
        failure = outcome.failure
      } else if (outcome.kind === GuidedInventoryKind.Failed) {
        if (invalidateOnFailure) result = outcome
        else failure = outcome.failure
      } else if (outcome.kind === GuidedInventoryKind.Refresh) {
        if (discovering && requesting) requestedId = id
        await read(reader)
      }
      return outcome.kind === GuidedInventoryKind.Connected
    } finally {
      if (version === generation) working = ''
      // Refresh advances the generation on this reader. A replacement or
      // unmount closes it, and its derived source can no longer be read.
      if (!reader.isClosed) inventoryBusy = false
    }
  }

  async function decide(entry: PlannedDecision): Promise<void> {
    const operation: InventoryOperation = {
      id: entry.choice.identity.identityId,
      requesting: entry.decision === 'askToJoin',
      run: () => source.act(entry),
    }
    await act(operation)
  }

  async function useKeyring(choice: ProviderIdentityChoice): Promise<void> {
    const operation: InventoryOperation = {
      id: choice.identity.identityId,
      run: () => source.use(choice),
    }
    await act(operation)
  }

  function recoveryScope(): () => boolean {
    const reader = source
    const version = generation
    const epoch = vault.sessionEpoch
    const account = draft
    return () =>
      reader === source &&
      version === generation &&
      vault.providerDraft === account &&
      epoch === vault.sessionEpoch
  }

  function recoveryConnection(identityId: string): () => Promise<boolean> {
    const reader = source
    return () => {
      if (reader !== source) return Promise.resolve(false)
      const operation: InventoryOperation = {
        id: identityId,
        run: () => reader.connectAdmitted(identityId),
      }
      return act(operation)
    }
  }

  function retryConnection(): void {
    const operation: InventoryOperation = {
      id: 'cloud',
      run: () => source.retryConnection(),
    }
    void act(operation)
  }

  function createRepository(): void {
    if (!result || result.kind !== GuidedInventoryKind.RepositoryUnavailable)
      return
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
      const checked = await reader.check(choice)
      if (version !== generation) return
      if (checked.isErr()) failure = checked.error
      else checks = [checked.value]
    } finally {
      if (version === generation) working = ''
      if (!reader.isClosed) inventoryBusy = false
    }
  }
</script>

<section
  class="guided-cloud-inventory grid min-w-0 gap-3"
  data-testid="guided-cloud-inventory"
  aria-labelledby="guided-inventory-title"
>
  {#if locationName}
    <p
      class="break-all text-sm text-muted-foreground"
      data-testid="guided-inventory-location"
    >
      {locationName}
    </p>
  {/if}
  <div class="flex min-w-0 items-center justify-between gap-2">
    <h3
      {@attach focusHeadingOnEntry}
      id="guided-inventory-title"
      data-testid="guided-inventory-title"
      class="flex min-w-0 items-baseline gap-2 text-xl font-semibold tracking-tight"
      tabindex="-1"
    >
      <span class="min-w-0"
        >{vault.t(
          listed.length && !connectionPending && !waiting
            ? I18N_KEYS.CloudInventoryChooseKeyring
            : I18N_KEYS.CloudInventoryTitle,
        )}</span
      >
      {#if listed.length && !connectionPending && !waiting}
        <span class="inventory-count">{listed.length}</span>
      {/if}
    </h3>
    {#if result && result.kind !== GuidedInventoryKind.Unaddressed && !waiting && !connectionPending}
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
  {#if connectionPending}
    <p>{vault.t(I18N_KEYS.CloudInventoryAdmitted)}</p>
    <button
      type="button"
      class="device-setup-primary"
      {disabled}
      data-testid="guided-inventory-retry-connection"
      onclick={retryConnection}
    >
      {vault.t(I18N_KEYS.CloudInventoryRetryConnection)}
    </button>
  {:else if vault.keyringRecovery.kind === KeyringRecoveryKind.Words}
    {@const join = vault.keyringRecovery.join}
    {@const connect = recoveryConnection(join.identityId)}
    {@const current = recoveryScope()}
    <KeyringRecoveryWords {vault} {join} {connect} {current} />
  {:else if !result}
    <p role="status" data-testid="guided-inventory-loading">
      {vault.t(I18N_KEYS.CloudInventoryLoading)}
      <span class="read-progress" aria-hidden="true"></span>
    </p>
  {:else if result.kind === GuidedInventoryKind.Failed || (choices && choices.isErr())}
    <p
      class="text-destructive"
      role="alert"
      data-testid="guided-inventory-error"
    >
      {result.kind === GuidedInventoryKind.Failed
        ? result.failure
        : vault.t(I18N_KEYS.CloudInventoryFailed)}
    </p>
  {:else if result.kind === GuidedInventoryKind.RepositoryUnavailable && setupView.kind === SetupDraftForm.Github}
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
      <div class="keyrings" data-testid="setup-identity-list">
        {#each choices.value as choice (choice.identity.identityId)}
          <GuidedInventoryKeyring
            {vault}
            {choice}
            {discovering}
            justRequested={justRequested(choice)}
            usable={source.canUse(choice)}
            repeatedName={choice.identity.name.state === 'named' &&
              repeatedNames.has(choice.identity.name.name.trim())}
            {disabled}
            onDecide={decide}
            onUse={useKeyring}
            onCheck={check}
          />
        {/each}
      </div>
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
  {#if !connectionPending && !waiting && result && (newShare || (choices && choices.isOk()))}
    {#if listed.length}<OptionDivider {vault} />{/if}
    <button
      type="button"
      class:local-keyring-path={listed.length > 0}
      class={listed.length
        ? 'sync-action device-setup-secondary'
        : 'sync-action device-setup-primary'}
      data-testid="guided-inventory-backup"
      {disabled}
      onclick={selectNew}
    >
      {#if localKeyring === 'new' || newShare}
        <Plus size={18} aria-hidden="true" class="shrink-0" />
      {:else}
        <RefreshCw size={18} aria-hidden="true" class="shrink-0" />
      {/if}
      <span class="min-w-0">
        <strong>{localActionLabel}</strong>
        {#if localContext}
          <span class="local-vault-name">{localContext}</span>
        {/if}
      </span>
      {#if listed.length && !creatingKeyring}<ArrowRight
          size={18}
          aria-hidden="true"
          class="ml-auto shrink-0"
        />{/if}
    </button>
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
  .read-progress {
    display: block;
    height: 3px;
    margin-top: 0.5rem;
    background: var(--setup-rule);
  }
  .read-progress::after {
    content: '';
    display: block;
    width: 25%;
    height: 100%;
    background: var(--setup-signal);
    transform: translateX(150%);
  }
  @media (prefers-reduced-motion: no-preference) {
    .read-progress::after {
      animation: reading 1.4s ease-in-out infinite alternate;
    }
  }
  @keyframes reading {
    from {
      transform: translateX(0);
    }
    to {
      transform: translateX(300%);
    }
  }

  .sync-action {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.65rem;
    overflow-wrap: anywhere;
  }
  .local-vault-name {
    display: block;
    font-size: 0.875rem;
    font-weight: 400;
    line-height: 1.4;
  }
  .sync-action:focus-visible {
    outline: 2px solid var(--setup-ink);
    outline-offset: 2px;
  }
  .guided-cloud-inventory button.local-keyring-path {
    justify-content: start;
    padding: 0.8rem 1rem;
    text-align: start;
    color: var(--setup-ink);
    border: 1px solid var(--input);
    text-decoration: none;
  }
  .inventory-count {
    flex: none;
    color: var(--setup-quiet);
    font: 0.875rem/1 var(--font-mono);
    letter-spacing: normal;
  }
  .keyrings {
    border-top: 1px solid var(--setup-rule);
  }
  .guided-cloud-inventory :global(button) {
    min-height: 44px;
    white-space: normal;
  }
</style>
