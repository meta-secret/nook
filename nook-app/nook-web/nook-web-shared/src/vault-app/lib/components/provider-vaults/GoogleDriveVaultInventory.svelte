<!--
What the signed-in Google account's Nook folder already holds, shown before
anything is written, one card per keyring.

With a keyring in use (adding a sync provider to it), each card carries
the one action Rust decided from this browser's key, and it runs at once: a
member continues, anyone else asks to join, a join asked before is checked
again. Or "Create a new keyring" saves the keyring in use there as a new
one, and connects.

On the recovery screen, with no keyring yet, each keyring offers the
decisions Rust allows, one button each, and a button runs its decision at
once. A keyring it brings here keeps Drive, and the page lands on the
keyrings page with it, its vaults on its card; otherwise the folder is read
again. A keyring recovered with a passphrase asks for its words, typed in
place of the list; once they let this browser in, it keeps Drive the same
way. An empty Drive can start protected creation on a fresh browser.
Checking which passkey opens a keyring decrypts in memory.
-->
<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import { match as matchChoices } from 'effect/Array'
  import { Button } from '$lib/components/ui/button'
  import { Lock, Plus, RefreshCw } from '@lucide/svelte'
  import type {
    KeyringDecision,
    NookProviderSource,
    ProviderKeyringChoice,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ProviderKeyringList from '$lib/components/provider-vaults/ProviderKeyringList.svelte'
  import SetupKeyringList from '$lib/components/provider-vaults/SetupKeyringList.svelte'
  import OptionDivider from '$lib/components/provider-vaults/OptionDivider.svelte'
  import { SetupRecoveryKind } from '$lib/components/provider-vaults/setup-keyring-offer'
  import {
    FirstRunActions,
    FirstRunKeyringAction,
    ProviderFolderBinding,
  } from '$lib/vault/first-run'
  import { KeyringControlViewKind } from '$lib/vault/keyring-control.svelte'
  import {
    KeyringDecisionText,
    KeyringRunKind,
    keyringChoices,
    type KeyringChoicesRequest,
    type PlannedDecision,
  } from '$lib/components/provider-vaults/keyring-plan.svelte'
  import KeyringJoinKeyGate from '$lib/components/provider-vaults/KeyringJoinKeyGate.svelte'
  import KeyringRecoveryWords from '$lib/components/provider-vaults/KeyringRecoveryWords.svelte'
  import {
    localKeyringAction,
    KeyringPlanActions,
    KeyringPlanOutcomeKind,
    type KeyringPlanRun,
  } from '$lib/vault/keyring-plan-actions'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringPages, type AddedKeyring } from '$lib/vault/keyring-pages'
  import { VaultOAuthActions } from '$lib/vault/oauth'
  import {
    KeyringJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/keyring-join-wait'
  import { AccessCheckActions, keyringOpens } from '$lib/vault/access-check'
  import {
    ConnectButtonLook,
    ConnectPlanKind,
    DriveInventoryViewKind,
    DrivePasskeyCheckKind,
    DriveVaultInventoryKind,
    listedVaults,
    type ConnectButtonAppearance,
    type ConnectPlanButton,
    type DriveInventoryView,
    type DriveVaultInventory,
    type ReadyConnection,
  } from '$lib/components/provider-vaults/drive-vault-inventory'

  import type { BackupRestore } from '$lib/vault/first-run'

  type DriveChoiceViews = Parameters<
    typeof matchChoices<ProviderKeyringChoice, DriveInventoryView>
  >[1]

  let {
    backupRestore = false,
    vault,
    accessToken,
    busy,
    onConnect,
    onCreateEmptyDrive,
    driveRecovery,
    connectButton,
  }: {
    backupRestore?: BackupRestore | false
    vault: VaultState
    /** The signed-in account's token; a new sign-in lists again. */
    accessToken: string
    busy: boolean
    /** Connect & sync. */
    onConnect: () => Promise<void>
    onCreateEmptyDrive: ((token: string) => Promise<void>) | false
    driveRecovery: boolean
    /** The step's one action button. */
    connectButton: Snippet<[ConnectPlanButton]>
  } = $props()

  let inventory = $state.raw<DriveVaultInventory>({
    kind: DriveVaultInventoryKind.Loading,
    token: '',
  })
  const checking = $derived(
    inventory.kind === DriveVaultInventoryKind.Loaded &&
      inventory.passkeyCheck.kind === DrivePasskeyCheckKind.Checking,
  )
  // The recovery decision that runs now: one at a time.
  const running = $derived(vault.keyringControl.recoveryDecision)
  const working = $derived(running.kind === KeyringRunKind.Running)
  // A join waiting for its key keeps the step still: one action at a time.
  const joinIdle = $derived(
    vault.keyringJoin.kind === KeyringJoinWaitKind.Idle,
  )
  const disabled = $derived(busy || working || checking || !joinIdle)

  const loading: DriveInventoryView = {
    kind: DriveInventoryViewKind.Loading,
    action: { kind: ConnectPlanKind.Pending },
  }
  const view = $derived.by((): DriveInventoryView => {
    const current = inventory
    switch (current.token) {
      case accessToken:
        break
      default:
        return loading
    }
    switch (current.kind) {
      case DriveVaultInventoryKind.Loading:
        return loading
      case DriveVaultInventoryKind.Failed:
        return { kind: DriveInventoryViewKind.ReadFailed }
      case DriveVaultInventoryKind.Loaded:
        break
    }
    const request: KeyringChoicesRequest = {
      ...listedVaults(current.listing),
      checks: current.checks,
      authenticated: vault.keyringInUse,
    }
    const action: ReadyConnection = {
      kind: ConnectPlanKind.Ready,
      run: onConnect,
    }
    const views: DriveChoiceViews = {
      onEmpty: () => ({
        kind: DriveInventoryViewKind.Empty,
        root: current.listing.root,
        action,
      }),
      onNonEmpty: (choices) => ({
        kind: DriveInventoryViewKind.Listed,
        choices,
        action,
      }),
    }
    return keyringChoices(request).match<DriveInventoryView>(
      matchChoices(views),
      (failure) => ({ kind: DriveInventoryViewKind.ChoicesFailed, failure }),
    )
  })

  const firstRun = $derived(new FirstRunActions(vault))
  const canCreate = $derived(
    driveRecovery &&
      onCreateEmptyDrive !== false &&
      view.kind === DriveInventoryViewKind.Empty &&
      firstRun.canCreateFromEmptyDrive(),
  )

  function createOnEmptyDrive(): void {
    if (!canCreate || disabled || onCreateEmptyDrive === false) return
    void onCreateEmptyDrive(accessToken)
  }

  const passkeys = $derived(new AccessCheckActions(vault))

  async function load(token: string): Promise<void> {
    passkeys.clearKeyring()
    const pending: DriveVaultInventory = {
      kind: DriveVaultInventoryKind.Loading,
      token,
    }
    inventory = pending
    const read = await new VaultOAuthActions(vault).listGoogleDriveVaults()
    if (inventory !== pending || token !== accessToken) return
    if (read.isErr()) {
      inventory = { kind: DriveVaultInventoryKind.Failed, token }
      vault.errorMsg = vault.t(read.error.translationKey)
      return
    }
    inventory = {
      kind: DriveVaultInventoryKind.Loaded,
      token,
      listing: read.value,
      checks: [],
      passkeyCheck: { kind: DrivePasskeyCheckKind.Idle },
    }
  }

  $effect(() => {
    const token = accessToken
    // Only a new sign-in lists again, not the state the listing reads.
    untrack(() => void load(token))
    return () => {
      passkeys.clearKeyring()
      // Invalidate a read or passkey check when this sign-in leaves the page.
      inventory = { kind: DriveVaultInventoryKind.Loading, token: '' }
    }
  })

  $effect(() => {
    void vault.keyringControl.evidenceEpoch
    return () => {
      passkeys.clearKeyring()
      if (inventory.kind === DriveVaultInventoryKind.Loaded) {
        inventory = {
          ...inventory,
          checks: [],
          passkeyCheck: { kind: DrivePasskeyCheckKind.Idle },
        }
      }
    }
  })

  /** One passkey tap: which listed keyring it opens, decrypted in memory. */
  async function checkPasskey(choice: ProviderKeyringChoice): Promise<void> {
    const token = accessToken
    if (
      inventory.kind !== DriveVaultInventoryKind.Loaded ||
      inventory.token !== token ||
      checking
    )
      return
    const keyringId = choice.keyring.keyringId
    const pending: DriveVaultInventory = {
      ...inventory,
      checks: [],
      passkeyCheck: { kind: DrivePasskeyCheckKind.Checking, keyringId },
    }
    inventory = pending
    const source: NookProviderSource = {
      kind: 'remote',
      source: { kind: 'googleDrive', accessToken: token },
    }
    const checked = await passkeys.checkKeyring(source)
    if (inventory !== pending || token !== accessToken) return
    if (checked.isErr()) {
      inventory = {
        ...pending,
        passkeyCheck: { kind: DrivePasskeyCheckKind.Idle },
      }
      vault.errorMsg = vault.t(checked.error.translationKey)
      return
    }
    const opened = checked.value.keyrings.some(
      (keyring) =>
        keyring.keyringId === keyringId && keyringOpens(keyring),
    )
    inventory = {
      ...pending,
      checks: [checked.value],
      passkeyCheck: opened
        ? { kind: DrivePasskeyCheckKind.Idle }
        : { kind: DrivePasskeyCheckKind.NoMatch, keyringId },
    }
  }

  async function keepAddedBeside(
    choice: ProviderKeyringChoice,
  ): Promise<void> {
    // The added keyring syncs in this account's Nook folder: the
    // sign-in is bound to it, then saved for that keyring.
    const folder = await new VaultOAuthActions(vault).connectGoogleVaultFolder()
    if (folder.isErr()) {
      vault.errorMsg = vault.t(folder.error.translationKey)
      return
    }
    const added: AddedKeyring = {
      keyringId: choice.keyring.keyringId,
      label: new KeyringDecisionText(vault).name(choice),
    }
    await new KeyringPages(vault).keyringAddedBeside(added)
  }

  /** Run one decision for its keyring, at once. A keyring it brings here
   * keeps Drive, with its vaults. A join waits for a new key of its own,
   * and a recovery passphrase for its words: their own steps take over.
   * Anything else, a failure included, reads the folder again. */
  async function runDecision(entry: PlannedDecision): Promise<void> {
    if (working) return
    const connect = connectionFor(entry.choice.keyring.keyringId)
    vault.keyringControl.recoveryDecision = {
      kind: KeyringRunKind.Running,
      pick: {
        keyringId: entry.choice.keyring.keyringId,
        decision: entry.decision,
      },
    }
    try {
      const source: NookProviderSource = {
        kind: 'remote',
        source: { kind: 'googleDrive', accessToken },
      }
      const run: KeyringPlanRun = { source, guidedDraft: vault.providerDraft, planned: [entry] }
      const ran = await new KeyringPlanActions(localKeyringAction(vault)).run(run)
      if (
        entry.choice.standing.kind === 'openedByPasskey' &&
        entry.decision === 'addToBrowser' &&
        inventory.kind === DriveVaultInventoryKind.Loaded
      )
        inventory = { ...inventory, checks: [] }
      if (ran.isErr()) {
        vault.errorMsg = ran.error.message(vault)
        await load(accessToken)
        return
      }
      switch (ran.value.kind) {
        case KeyringPlanOutcomeKind.Applied:
          if (
            entry.decision === 'addToBrowser' ||
            entry.decision === 'finishJoining'
          ) {
            await connect()
            return
          }
          break
        case KeyringPlanOutcomeKind.AddedBeside:
          await keepAddedBeside(entry.choice)
          return
        case KeyringPlanOutcomeKind.WaitsForKey:
        case KeyringPlanOutcomeKind.RecoveryWordsNext:
          return
      }
      await load(accessToken)
    } finally {
      vault.keyringControl.recoveryDecision = { kind: KeyringRunKind.Idle }
    }
  }

  /** Adding a sync provider to the keyring in use: each keyring runs its
   * one setup action at once, and nothing is planned. */
  const setupMode = $derived(vault.keyringInUse)
  /** The keyring a setup action runs for; empty while none runs. */
  let workingOn = $state('')

  /** What a picked setup action runs for one keyring: Continue on one
   * already here runs nothing before connecting. */
  function decisionsFor(
    action: FirstRunKeyringAction,
  ): (choice: ProviderKeyringChoice) => readonly PlannedDecision[] {
    return (choice) => {
      const planned = (
        decision: KeyringDecision,
      ): readonly PlannedDecision[] => [{ choice, decision }]
      switch (action) {
        case FirstRunKeyringAction.Continue:
          return choice.setup.kind === 'continue'
            ? planned(choice.setup.decision)
            : []
        case FirstRunKeyringAction.AskToJoin:
          return planned('askToJoin')
        case FirstRunKeyringAction.CheckJoin:
          return planned('finishJoining')
      }
    }
  }

  /** The handler of one setup action: it runs for the keyring picked. A
   * keyring brought here (Continue, or a join found approved) completes the
   * step as first run does: the provider connects and syncs. One added
   * beside the keyring in use ends adding the provider on the hub instead:
   * nothing is set up for the keyring in use. Otherwise the folder is read
   * again unless a join waits for its own key. */
  function act(
    action: FirstRunKeyringAction,
  ): (choice: ProviderKeyringChoice) => Promise<void> {
    const decide = decisionsFor(action)
    return async (choice) => {
      workingOn = choice.keyring.keyringId
      try {
        const source: NookProviderSource = {
          kind: 'remote',
          source: { kind: 'googleDrive', accessToken },
        }
        const run: KeyringPlanRun = {
          source,
          guidedDraft: vault.providerDraft,
          planned: decide(choice),
        }
        const ran = await new KeyringPlanActions(localKeyringAction(vault)).run(run)
        if (
          choice.standing.kind === 'openedByPasskey' &&
          action === FirstRunKeyringAction.Continue &&
          inventory.kind === DriveVaultInventoryKind.Loaded
        )
          inventory = { ...inventory, checks: [] }
        if (ran.isErr()) vault.errorMsg = ran.error.message(vault)
        else if (
          ran.value.kind === KeyringPlanOutcomeKind.WaitsForKey ||
          ran.value.kind === KeyringPlanOutcomeKind.RecoveryWordsNext
        )
          return
        else if (ran.value.kind === KeyringPlanOutcomeKind.AddedBeside) {
          await keepAddedBeside(choice)
          return
        } else if (action !== FirstRunKeyringAction.AskToJoin) {
          await onConnect()
          return
        }
        await load(accessToken)
      } finally {
        workingOn = ''
      }
    }
  }

  /** The name of the keyring in use, which the new-keyring option saves. */
  const keyringInUse = $derived(
    vault.keyringControl.view.kind === KeyringControlViewKind.Ready
      ? vault.keyringControl.view.snapshot.keyringLabel
      : '',
  )

  /** A keyring recovered or joined here keeps Drive: the Nook folder is
   * bound, the keyring's log syncs, and the page lands on the keyrings page
   * with it. */
  function connectionFor(keyringId: string): () => Promise<boolean> {
    const restore = backupRestore
    if (!restore)
      return () => new FirstRunActions(vault).connectRecoveredKeyring(ProviderFolderBinding.DriveFolder)
    const epoch = vault.sessionEpoch
    const account = accessToken
    const selection: Parameters<BackupRestore>[0] = {
      keyringId,
      current: () => vault.sessionEpoch === epoch && account === accessToken,
    }
    return () => restore(selection)
  }

  const button = $derived.by((): ConnectButtonAppearance => {
    const busy = working || checking || workingOn !== ''
    if (setupMode) {
      const detail: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.ProviderIdentitiesNewIdentityDetail,
        replacements: { identity: keyringInUse },
      }
      return {
        busy,
        label: vault.t(I18N_KEYS.FirstRunSyncCreateTitle),
        detail: keyringInUse
          ? vault.t(detail)
          : vault.t(I18N_KEYS.FirstRunSyncCreateBody),
        look: ConnectButtonLook.NewKeyring,
      }
    }
    return {
      busy,
      label: '',
      detail: '',
      look: ConnectButtonLook.Primary,
    }
  })
</script>

{#snippet reveal(choice: ProviderKeyringChoice)}
  {#if inventory.kind === DriveVaultInventoryKind.Loaded}
    {@const check = inventory.passkeyCheck}
    {#if choice.passkey_check === 'Available'}
      <Button
        variant="plain"
        class="inline-flex min-h-8 max-w-full items-center gap-1.5 rounded-sm text-left text-sm text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-60"
        title={vault.t(I18N_KEYS.ProviderVaultsDeviceHint)}
        data-testid="provider-keyring-find-passkey"
        disabled={disabled || workingOn !== ''}
        onclick={() => void checkPasskey(choice)}
      >
        {#if check.kind === DrivePasskeyCheckKind.Checking && check.keyringId === choice.keyring.keyringId}
          <RefreshCw class="size-4 animate-spin" aria-hidden="true" />
          {vault.t(I18N_KEYS.AccessCheckChecking)}
        {:else}
          <Lock class="size-3.5 shrink-0" aria-hidden="true" />
          {vault.t(
            backupRestore
              ? I18N_KEYS.ExistingBackupShowKeyringDetails
              : driveRecovery
                ? I18N_KEYS.FirstRunShowBackupDetails
                : I18N_KEYS.AccessCheckEntryLink,
          )}
        {/if}
      </Button>
    {/if}
    {#if check.kind === DrivePasskeyCheckKind.NoMatch && check.keyringId === choice.keyring.keyringId}
      <p class="text-xs text-muted-foreground" role="status">
        {vault.t(I18N_KEYS.ProviderVaultsRevealNoMatch)}
      </p>
    {/if}
  {/if}
{/snippet}

{#if vault.keyringRecovery.kind === KeyringRecoveryKind.Words}
  <KeyringRecoveryWords
    guided={Boolean(backupRestore)}
    {vault}
    join={vault.keyringRecovery.join}
    connect={connectionFor(vault.keyringRecovery.join.keyringId)}
  />
{:else if view.kind === DriveInventoryViewKind.Loading}
  <p
    class="flex items-center gap-2 text-[11px] text-muted-foreground"
    role="status"
    data-testid="google-drive-vaults-loading"
  >
    <RefreshCw class="size-3.5 animate-spin" aria-hidden="true" />
    {vault.t(I18N_KEYS.ProviderVaultsLoading)}
  </p>
{:else if view.kind === DriveInventoryViewKind.ChoicesFailed}
  <p class="text-xs text-destructive" role="alert">
    {vault.t(view.failure.translationKey)}
  </p>
{:else if view.kind === DriveInventoryViewKind.Empty && driveRecovery}
  <p
    class="text-sm text-muted-foreground"
    role="status"
    data-testid="google-drive-vaults-empty"
  >
    {vault.t(backupRestore ? I18N_KEYS.ExistingBackupEmpty : I18N_KEYS.FirstRunSyncEmpty)}
  </p>
  {#if canCreate}
    <Button
      type="button"
      data-testid="google-drive-create-keyring"
      {disabled}
      onclick={createOnEmptyDrive}
    >
      <Plus class="size-4" aria-hidden="true" />
      {vault.t(I18N_KEYS.ProviderVaultsCreateKeyring)}
    </Button>
  {/if}
{:else if view.kind === DriveInventoryViewKind.Empty && view.root === 'absent'}
  <p
    class="text-[11px] text-pretty text-muted-foreground"
    data-testid="google-folder-on-connect"
  >
    {vault.t(I18N_KEYS.ProviderVaultsRootAbsent)}
  </p>
{:else if view.kind === DriveInventoryViewKind.Empty}
  <p
    class="text-[11px] text-pretty text-muted-foreground"
    data-testid="google-drive-vaults-empty"
  >
    {vault.t(I18N_KEYS.ProviderVaultsRootEmpty)}
  </p>
{:else if view.kind === DriveInventoryViewKind.Listed}
  {@const compact = { reveal }}
  <div class="w-full max-w-lg space-y-2" data-testid="google-drive-vaults">
    <p class="nk-subpanel-head">
      {vault.t(backupRestore ? I18N_KEYS.ExistingBackupFound : I18N_KEYS.ProviderVaultsListTitle)}
    </p>
    {#if setupMode}
      <SetupKeyringList
        {vault}
        guided={Boolean(backupRestore)}
        choices={view.choices}
        working={workingOn}
        {disabled}
        {compact}
        onContinue={act(FirstRunKeyringAction.Continue)}
        onAskToJoin={act(FirstRunKeyringAction.AskToJoin)}
        onCheck={act(FirstRunKeyringAction.CheckJoin)}
        recovery={{ kind: SetupRecoveryKind.NotOffered }}
      />
    {:else}
      <ProviderKeyringList
        {vault}
        guided={Boolean(backupRestore)}
        choices={view.choices}
        run={running}
        {disabled}
        {checking}
        {compact}
        onDecide={runDecision}
        onFindPasskey={checkPasskey}
      />
    {/if}
  </div>
{/if}
<KeyringJoinKeyGate {vault} onRequested={() => load(accessToken)} />
{#if setupMode && view.kind === DriveInventoryViewKind.Listed}
  <OptionDivider {vault} />
{/if}
{#if vault.keyringRecovery.kind === KeyringRecoveryKind.None && !driveRecovery && 'action' in view}
  {@const plan: ConnectPlanButton = { ...button, action: view.action }}
  {@render connectButton(plan)}
{/if}
