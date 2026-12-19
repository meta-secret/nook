<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { getContext, hasContext, untrack } from 'svelte'
  import {
    GuidedCloudCreation,
    type CloudCreationChoice,
  } from '../login/guided-cloud-creation'
  import { SetupDraftForm, SetupDraftViews } from '../setup-draft-view'
  import { GithubDraftText } from '$lib/components/github-provider-setup-state'
  import { focusHeadingOnEntry } from '$lib/components/login/focus-after-render'
  import { ChevronRight, Plus, RefreshCw } from '@lucide/svelte'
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
    KeyringJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/keyring-join-wait'
  import {
    keyringChoices,
    repeatedKeyringNames,
    type KeyringChoicesRequest,
    type PlannedDecision,
  } from './keyring-plan.svelte'
  import { InventoryStandingKind } from './inventory-tag-status'
  import {
    recoverableWithPassphrase,
    SetupKeyringOffer,
    setupKeyringOffer,
  } from './setup-keyring-offer'
  import GuidedInventoryKeyring from './GuidedInventoryKeyring.svelte'
  import KeyringJoinKeyGate from './KeyringJoinKeyGate.svelte'
  import KeyringRecoveryWords from './KeyringRecoveryWords.svelte'

  type ProviderDraft = GuidedCloudInventorySource['draft']
  type ProviderKeyringChoice = PlannedDecision['choice']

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
  let checks = $state.raw<KeyringChoicesRequest['checks']>([])
  let failure = $state('')
  let connectionPending = $state(false)
  let working = $state('')
  let generation = 0
  const waiting = $derived(
    vault.keyringJoin.kind !== KeyringJoinWaitKind.Idle ||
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
    const request: KeyringChoicesRequest = {
      ...result.listing,
      checks,
      authenticated: source.keyringInUse,
    }
    return keyringChoices(request)
  })

  const listed = $derived(choices && choices.isOk() ? choices.value : [])
  // A provider may briefly return its pre-request listing. Keep this key
  // available for approval until the request resolves or the source changes.
  let requestedId = $state('')
  const pendingRequest = $derived(
    discovering &&
      (listed.some((choice) => setupKeyringOffer(choice) === SetupKeyringOffer.Check) ||
        (Boolean(requestedId) &&
          !listed.some(
            (choice) =>
              choice.keyring.keyringId === requestedId &&
              (choice.standing.kind === 'joinDenied' ||
                choice.setup.kind === 'continue'),
          ))),
  )
  function justRequested(choice: ProviderKeyringChoice): boolean {
    return (
      pendingRequest &&
      requestedId === choice.keyring.keyringId &&
      choice.setup.kind === 'requestToJoin' &&
      choice.standing.kind !== 'joinDenied'
    )
  }

  const requestGuidanceId = $props.id()
  const deviceGuidanceId = requestGuidanceId + '-device'
  function needsApproval(choice: ProviderKeyringChoice): boolean {
    return choice.decisions.includes('askToJoin') && !justRequested(choice)
  }
  const missingDeviceKeys = $derived(
    discovering
      ? listed.filter((choice) =>
          choice.standing.kind === InventoryStandingKind.DeviceKeyNotMember &&
          needsApproval(choice),
        )
      : [],
  )

  const localKeyring = $derived.by(() => {
    if (discovering) return 'new'
    const active = vault.keyringControl.snapshot
    if (!active || active.standing !== 'member') return 'local'
    if (!result || result.kind !== GuidedInventoryKind.Loaded) return 'local'
    // Both a legacy vault and an empty control-log directory can name the
    // keyring. Only a log Rust actually read confirms it already exists here.
    const matches = [
      ...result.listing.keyrings,
      ...result.listing.vaults,
    ].filter(({ keyring }) => keyring.keyringId === active.keyringId)
    if (matches.some(({ keyring }) => keyring.log.state === 'read'))
      return 'existing'
    return matches.length ? 'referenced' : 'local'
  })
  const creatingKeyring = $derived(!newShare && localKeyring === 'new')
  const inDrive = $derived(
    draft.type === 'oauth-file' && draft.preset === 'google-drive',
  )
  const showCreate = $derived(
    !connectionPending &&
      !waiting &&
      Boolean(result) &&
      (newShare || (choices ? choices.isOk() : false)),
  )
  const settled = $derived(
    !connectionPending && !waiting && (choices ? choices.isOk() : false),
  )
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
    repeatedKeyringNames(choices && choices.isOk() ? choices.value : []),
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

  $effect(() => {
    void vault.keyringControl.evidenceEpoch
    const current = source
    return () => {
      current.clearChecks()
      checks = []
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
      id: entry.choice.keyring.keyringId,
      requesting: entry.decision === 'askToJoin',
      run: () => source.act(entry),
    }
    await act(operation)
  }

  async function useKeyring(choice: ProviderKeyringChoice): Promise<void> {
    const operation: InventoryOperation = {
      id: choice.keyring.keyringId,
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

  function recoveryConnection(keyringId: string): () => Promise<boolean> {
    const reader = source
    return () => {
      if (reader !== source) return Promise.resolve(false)
      const operation: InventoryOperation = {
        id: keyringId,
        run: () => reader.connectAdmitted(keyringId),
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
  async function check(choice: ProviderKeyringChoice): Promise<void> {
    if (disabled) return
    const version = generation
    const reader = source
    working = choice.keyring.keyringId
    inventoryBusy = true
    failure = ''
    try {
      checks = []
      const epoch = vault.keyringControl.evidenceEpoch
      const checked = await reader.check(choice)
      if (
        version !== generation ||
        epoch !== vault.keyringControl.evidenceEpoch
      )
        return
      if (checked.isErr()) failure = checked.error
      else checks = [checked.value]
    } finally {
      if (version === generation) working = ''
      if (!reader.isClosed) inventoryBusy = false
    }
  }
</script>

{#snippet createAction()}
  <Button
    variant="plain"
    class="create-card"
    data-testid="guided-inventory-backup"
    {...creatingKeyring
      ? {
          'aria-labelledby': 'guided-inventory-create-title',
          'aria-describedby': 'guided-inventory-create-hint',
        }
      : {}}
    {disabled}
    onclick={selectNew}
  >
    <span class="create-icon">
      {#if localKeyring === 'new' || newShare}
        <Plus size={listed.length ? 18 : 22} aria-hidden="true" />
      {:else}
        <RefreshCw size={listed.length ? 16 : 20} aria-hidden="true" />
      {/if}
    </span>
    <span class="create-text">
      <strong id="guided-inventory-create-title">{localActionLabel}</strong>
      {#if localContext}
        <span class="local-vault-name">{localContext}</span>
      {:else if creatingKeyring}
        <span id="guided-inventory-create-hint"
          >{vault.t(
            inDrive
              ? I18N_KEYS.CloudInventoryCreateHintDrive
              : I18N_KEYS.CloudInventoryCreateHintCloud,
          )}</span
        >
      {/if}
    </span>
    {#if !listed.length}<ChevronRight
        class="create-chevron"
        size={18}
        aria-hidden="true"
      />{/if}
  </Button>
{/snippet}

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
      class="inventory-caption"
      tabindex="-1"
    >
      <span class="min-w-0"
        >{vault.t(
          inDrive
            ? I18N_KEYS.CloudInventoryInDrive
            : I18N_KEYS.CloudInventoryInCloud,
        )}</span
      >
      {#if settled}
        <span aria-hidden="true">·</span>
        {#if listed.length}
          <span class="inventory-count">{listed.length}</span>
        {:else}
          <span role="status" data-testid="guided-inventory-empty"
            >{vault.t(I18N_KEYS.CloudInventoryNoneYet)}</span
          >
        {/if}
      {/if}
    </h3>
    {#if result && result.kind !== GuidedInventoryKind.Unaddressed && !waiting && !connectionPending}
      <Button
        variant="plain"
        class="inventory-refresh"
        data-testid="guided-inventory-refresh"
        {disabled}
        aria-label={vault.t(I18N_KEYS.StatusBarRefresh)}
        onclick={() => void read(source)}
      >
        <RefreshCw size={14} aria-hidden="true" />
      </Button>
    {/if}
  </div>
  {#if connectionPending}
    <p>{vault.t(I18N_KEYS.CloudInventoryAdmitted)}</p>
    <Button
      variant="setup"
      {disabled}
      data-testid="guided-inventory-retry-connection"
      onclick={retryConnection}
    >
      {vault.t(I18N_KEYS.CloudInventoryRetryConnection)}
    </Button>
  {:else if vault.keyringRecovery.kind === KeyringRecoveryKind.Words}
    {@const join = vault.keyringRecovery.join}
    {@const connect = recoveryConnection(join.keyringId)}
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
    <Button
      variant="setup"
      data-testid="guided-inventory-create-repository"
      {disabled}
      onclick={createRepository}
    >
      {vault.t(I18N_KEYS.CloudInventoryCreateRepository)}
    </Button>
  {:else if newShare}
    <p role="status" data-testid="guided-inventory-unaddressed">
      {vault.t(I18N_KEYS.CloudInventoryIcloudScope)}
    </p>
  {:else if choices && choices.isOk() && choices.value.length}
    {#if discovering}
      {#if missingDeviceKeys.length}
        <p class="access-notice" id={deviceGuidanceId} data-testid="guided-inventory-access-notice">
          {vault.t(missingDeviceKeys.some(recoverableWithPassphrase)
            ? I18N_KEYS.CloudInventoryDeviceRecoveryNotice
            : I18N_KEYS.CloudInventoryDeviceAccessNotice)}
        </p>
        {#if listed.some((choice) => choice.standing.kind !== InventoryStandingKind.DeviceKeyNotMember && needsApproval(choice))}
          <span class="sr-only" id={requestGuidanceId}>{vault.t(I18N_KEYS.CloudInventoryRequestGuidance)}</span>
        {/if}
      {:else if listed.some((choice) => setupKeyringOffer(choice) === SetupKeyringOffer.Check || choice.decisions.includes('askToJoin'))}
        <p class="access-notice" id={requestGuidanceId} data-testid="guided-inventory-request-guidance">
          {vault.t(I18N_KEYS.CloudInventoryRequestGuidance)}
        </p>
      {/if}
    {/if}
    <div class="keyrings" data-testid="setup-keyring-list">
        {#each choices.value as choice (choice.keyring.keyringId)}
          <GuidedInventoryKeyring
            {vault}
            {choice}
            {discovering}
            requestGuidanceId={choice.standing.kind === InventoryStandingKind.DeviceKeyNotMember
              ? deviceGuidanceId
              : requestGuidanceId}
            justRequested={justRequested(choice)}
            usable={source.canUse(choice)}
            repeatedName={choice.keyring.name.state === 'named' &&
              repeatedNames.has(choice.keyring.name.name.trim())}
            {disabled}
            onDecide={decide}
            onUse={useKeyring}
            onCheck={check}
          />
        {/each}
        {#if showCreate}{@render createAction()}{/if}
    </div>
  {/if}
  {#if failure}<p
      role="alert"
      class="text-destructive"
      data-testid="guided-inventory-action-error"
    >
      {failure}
    </p>{/if}
  <KeyringJoinKeyGate {vault} onRequested={() => read(source)} />
  {#if showCreate && !listed.length}{@render createAction()}{/if}
  {#if onEdit && !waiting}<Button
      variant="setup-secondary"
      data-testid="guided-inventory-edit"
      {disabled}
      onclick={onEdit}>{vault.t(I18N_KEYS.CloudInventoryLocation)}</Button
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

  .inventory-caption {
    display: flex;
    min-width: 0;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 0.4rem;
    color: var(--setup-quiet);
    font: 500 0.6875rem/1.4 var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .access-notice {
    color: var(--setup-quiet);
    font-size: 0.9375rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .inventory-count {
    color: var(--setup-ink);
  }
  .guided-cloud-inventory :global(button.inventory-refresh) {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.75rem;
    min-height: 2.75rem;
    border-radius: var(--radius);
    color: var(--setup-quiet);
    transition: color 120ms;
  }
  .guided-cloud-inventory :global(.inventory-refresh:hover:enabled) {
    color: var(--setup-ink);
  }
  .guided-cloud-inventory :global(.inventory-refresh:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 0;
  }
  .guided-cloud-inventory :global(.inventory-refresh:disabled) {
    opacity: 0.5;
  }
  .keyrings {
    display: grid;
    gap: 0.5rem;
    container: keyrings / inline-size;
  }
  .guided-cloud-inventory :global(.create-card) {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.875rem;
    width: 100%;
    padding: 1rem;
    border-radius: var(--button-radius-compact);
    color: var(--foreground);
    text-align: start;
    background: var(--card);
  }
  .guided-cloud-inventory :global(.create-card:hover:enabled) {
    background: var(--accent);
  }
  .guided-cloud-inventory :global(.create-card:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .guided-cloud-inventory :global(.create-card:disabled) {
    opacity: 0.55;
  }
  .create-icon {
    display: grid;
    place-items: center;
    color: var(--foreground);
  }
  .create-text {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: 0.875rem;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .create-text strong {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .guided-cloud-inventory :global(.create-card .create-chevron) {
    color: var(--muted-foreground);
    transition: transform 120ms, color 120ms;
  }
  .guided-cloud-inventory :global(.create-card:hover:enabled .create-chevron) {
    color: var(--foreground);
    transform: translateX(2px);
  }
  .guided-cloud-inventory :global(button) {
    min-height: 44px;
    white-space: normal;
  }
</style>
