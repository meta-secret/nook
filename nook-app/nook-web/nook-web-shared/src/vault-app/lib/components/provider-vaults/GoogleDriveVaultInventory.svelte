<!--
What the signed-in Google account's Nook folder already holds, shown before
anything is written, one card per identity.

With an identity in use (adding a sync provider to it), each card carries
the one action Rust decided from this browser's key, and it runs at once: a
member continues, anyone else asks to join, a join asked before is checked
again. Or "Create a new identity" saves the identity in use there as a new
one, and connects.

On the recovery screen, with no identity yet, each identity offers the
decisions Rust allows, one button each, and a button runs its decision at
once. A keyring it brings here keeps Drive, and the page lands on the
keyrings page with it, its vaults on its card; otherwise the folder is read
again. A keyring recovered with a passphrase asks for its words, typed in
place of the list; once they let this browser in, it keeps Drive the same
way. An empty Drive can start protected creation on a fresh browser.
Checking which passkey opens an identity decrypts in memory.
-->
<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import { ok, type Result } from 'neverthrow'
  import { Button } from '$lib/components/ui/button'
  import { Lock, Plus, RefreshCw } from '@lucide/svelte'
  import type {
    IdentityDecision,
    NookProviderSource,
    ProviderIdentityChoice,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ProviderIdentityList from '$lib/components/provider-vaults/ProviderIdentityList.svelte'
  import SetupIdentityList from '$lib/components/provider-vaults/SetupIdentityList.svelte'
  import OptionDivider from '$lib/components/provider-vaults/OptionDivider.svelte'
  import { SetupRecoveryKind } from '$lib/components/provider-vaults/setup-identity-offer'
  import {
    FirstRunActions,
    FirstRunIdentityAction,
    ProviderFolderBinding,
  } from '$lib/vault/first-run'
  import { IdentityControlViewKind } from '$lib/vault/identity-control.svelte'
  import {
    IdentityDecisionText,
    IdentityRunKind,
    identityChoices,
    type IdentityChoicesFailure,
    type IdentityChoicesRequest,
    type PlannedDecision,
  } from '$lib/components/provider-vaults/identity-plan.svelte'
  import IdentityJoinKeyGate from '$lib/components/provider-vaults/IdentityJoinKeyGate.svelte'
  import KeyringRecoveryWords from '$lib/components/provider-vaults/KeyringRecoveryWords.svelte'
  import {
    localIdentityAction,
    IdentityPlanActions,
    IdentityPlanOutcomeKind,
    type IdentityPlanRun,
  } from '$lib/vault/identity-plan-actions'
  import type { VaultState } from '$lib/vault.svelte'
  import { IdentityPages, type AddedKeyring } from '$lib/vault/identity-pages'
  import { VaultOAuthActions } from '$lib/vault/oauth'
  import {
    IdentityJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/identity-join-wait'
  import { AccessCheckActions, identityOpens } from '$lib/vault/access-check'
  import {
    ConnectButtonLook,
    DrivePasskeyCheckKind,
    DriveVaultInventoryKind,
    listedVaults,
    type ConnectPlanButton,
    type DriveVaultInventory,
  } from '$lib/components/provider-vaults/drive-vault-inventory'

  import type { BackupRestore } from '$lib/vault/first-run'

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
  const running = $derived(vault.identityControl.recoveryDecision)
  const working = $derived(running.kind === IdentityRunKind.Running)
  // A join waiting for its key keeps the step still: one action at a time.
  const joinIdle = $derived(
    vault.identityJoin.kind === IdentityJoinWaitKind.Idle,
  )
  const disabled = $derived(busy || working || checking || !joinIdle)

  const choices = $derived.by(
    (): Result<readonly ProviderIdentityChoice[], IdentityChoicesFailure> => {
      if (
        inventory.token !== accessToken ||
        inventory.kind !== DriveVaultInventoryKind.Loaded
      )
        return ok([])
      const listed = listedVaults(inventory.listing)
      const request: IdentityChoicesRequest = {
        vaults: listed.vaults,
        identities: listed.identities,
        checks: inventory.checks,
        authenticated: vault.identityInUse,
      }
      return identityChoices(request)
    },
  )

  const listedIdentities = $derived(choices.isOk() ? choices.value.length : 0)
  const firstRun = $derived(new FirstRunActions(vault))
  const verifiedEmpty = $derived(
    inventory.kind === DriveVaultInventoryKind.Loaded &&
      inventory.token === accessToken &&
      (inventory.listing.root === 'absent' ||
        (choices.isOk() && listedIdentities === 0)),
  )
  const canCreate = $derived(
    driveRecovery &&
      onCreateEmptyDrive !== false &&
      verifiedEmpty &&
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
    void vault.identityControl.evidenceEpoch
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

  /** One passkey tap: which listed identity it opens, decrypted in memory. */
  async function checkPasskey(choice: ProviderIdentityChoice): Promise<void> {
    const token = accessToken
    if (
      inventory.kind !== DriveVaultInventoryKind.Loaded ||
      inventory.token !== token ||
      checking
    )
      return
    const identityId = choice.identity.identityId
    const pending: DriveVaultInventory = {
      ...inventory,
      checks: [],
      passkeyCheck: { kind: DrivePasskeyCheckKind.Checking, identityId },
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
    const opened = checked.value.identities.some(
      (identity) =>
        identity.identityId === identityId && identityOpens(identity),
    )
    inventory = {
      ...pending,
      checks: [checked.value],
      passkeyCheck: opened
        ? { kind: DrivePasskeyCheckKind.Idle }
        : { kind: DrivePasskeyCheckKind.NoMatch, identityId },
    }
  }

  async function keepAddedBeside(
    choice: ProviderIdentityChoice,
  ): Promise<void> {
    // The added keyring syncs in this account's Nook folder: the
    // sign-in is bound to it, then saved for that keyring.
    const folder = await new VaultOAuthActions(vault).connectGoogleVaultFolder()
    if (folder.isErr()) {
      vault.errorMsg = vault.t(folder.error.translationKey)
      return
    }
    const added: AddedKeyring = {
      identityId: choice.identity.identityId,
      label: new IdentityDecisionText(vault).name(choice),
    }
    await new IdentityPages(vault).keyringAddedBeside(added)
  }

  /** Run one decision for its keyring, at once. A keyring it brings here
   * keeps Drive, with its vaults. A join waits for a new key of its own,
   * and a recovery passphrase for its words: their own steps take over.
   * Anything else, a failure included, reads the folder again. */
  async function runDecision(entry: PlannedDecision): Promise<void> {
    if (working) return
    const connect = connectionFor(entry.choice.identity.identityId)
    vault.identityControl.recoveryDecision = {
      kind: IdentityRunKind.Running,
      pick: {
        identityId: entry.choice.identity.identityId,
        decision: entry.decision,
      },
    }
    try {
      const source: NookProviderSource = {
        kind: 'remote',
        source: { kind: 'googleDrive', accessToken },
      }
      const run: IdentityPlanRun = { source, guidedDraft: vault.providerDraft, planned: [entry] }
      const ran = await new IdentityPlanActions(localIdentityAction(vault)).run(run)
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
        case IdentityPlanOutcomeKind.Applied:
          if (
            entry.decision === 'addToBrowser' ||
            entry.decision === 'finishJoining'
          ) {
            await connect()
            return
          }
          break
        case IdentityPlanOutcomeKind.AddedBeside:
          await keepAddedBeside(entry.choice)
          return
        case IdentityPlanOutcomeKind.WaitsForKey:
        case IdentityPlanOutcomeKind.RecoveryWordsNext:
          return
      }
      await load(accessToken)
    } finally {
      vault.identityControl.recoveryDecision = { kind: IdentityRunKind.Idle }
    }
  }

  /** Adding a sync provider to the identity in use: each identity runs its
   * one setup action at once, and nothing is planned. */
  const setupMode = $derived(vault.identityInUse)
  /** The identity a setup action runs for; empty while none runs. */
  let workingOn = $state('')

  /** What a picked setup action runs for one identity: Continue on one
   * already here runs nothing before connecting. */
  function decisionsFor(
    action: FirstRunIdentityAction,
  ): (choice: ProviderIdentityChoice) => readonly PlannedDecision[] {
    return (choice) => {
      const planned = (
        decision: IdentityDecision,
      ): readonly PlannedDecision[] => [{ choice, decision }]
      switch (action) {
        case FirstRunIdentityAction.Continue:
          return choice.setup.kind === 'continue'
            ? planned(choice.setup.decision)
            : []
        case FirstRunIdentityAction.AskToJoin:
          return planned('askToJoin')
        case FirstRunIdentityAction.CheckJoin:
          return planned('finishJoining')
      }
    }
  }

  /** The handler of one setup action: it runs for the identity picked. An
   * identity brought here (Continue, or a join found approved) completes the
   * step as first run does: the provider connects and syncs. One added
   * beside the identity in use ends adding the provider on the hub instead:
   * nothing is set up for the identity in use. Otherwise the folder is read
   * again unless a join waits for its own key. */
  function act(
    action: FirstRunIdentityAction,
  ): (choice: ProviderIdentityChoice) => Promise<void> {
    const decide = decisionsFor(action)
    return async (choice) => {
      workingOn = choice.identity.identityId
      try {
        const source: NookProviderSource = {
          kind: 'remote',
          source: { kind: 'googleDrive', accessToken },
        }
        const run: IdentityPlanRun = {
          source,
          guidedDraft: vault.providerDraft,
          planned: decide(choice),
        }
        const ran = await new IdentityPlanActions(localIdentityAction(vault)).run(run)
        if (
          choice.standing.kind === 'openedByPasskey' &&
          action === FirstRunIdentityAction.Continue &&
          inventory.kind === DriveVaultInventoryKind.Loaded
        )
          inventory = { ...inventory, checks: [] }
        if (ran.isErr()) vault.errorMsg = ran.error.message(vault)
        else if (
          ran.value.kind === IdentityPlanOutcomeKind.WaitsForKey ||
          ran.value.kind === IdentityPlanOutcomeKind.RecoveryWordsNext
        )
          return
        else if (ran.value.kind === IdentityPlanOutcomeKind.AddedBeside) {
          await keepAddedBeside(choice)
          return
        } else if (action !== FirstRunIdentityAction.AskToJoin) {
          await onConnect()
          return
        }
        await load(accessToken)
      } finally {
        workingOn = ''
      }
    }
  }

  /** The name of the identity in use, which the new-identity option saves. */
  const identityInUse = $derived(
    vault.identityControl.view.kind === IdentityControlViewKind.Ready
      ? vault.identityControl.view.snapshot.identityLabel
      : '',
  )

  /** A keyring recovered or joined here keeps Drive: the Nook folder is
   * bound, the keyring's log syncs, and the page lands on the keyrings page
   * with it. */
  function connectionFor(identityId: string): () => Promise<boolean> {
    const restore = backupRestore
    if (!restore)
      return () => new FirstRunActions(vault).connectRecoveredKeyring(ProviderFolderBinding.DriveFolder)
    const epoch = vault.sessionEpoch
    const account = accessToken
    const selection: Parameters<BackupRestore>[0] = {
      identityId,
      current: () => vault.sessionEpoch === epoch && account === accessToken,
    }
    return () => restore(selection)
  }

  const button = $derived.by((): ConnectPlanButton => {
    const busy =
      inventory.token !== accessToken ||
      inventory.kind === DriveVaultInventoryKind.Loading ||
      working ||
      checking ||
      workingOn !== ''
    if (setupMode) {
      const detail: Parameters<typeof vault.t>[0] = {
        key: I18N_KEYS.ProviderIdentitiesNewIdentityDetail,
        replacements: { identity: identityInUse },
      }
      return {
        busy,
        label: vault.t(I18N_KEYS.FirstRunSyncCreateTitle),
        detail: identityInUse
          ? vault.t(detail)
          : vault.t(I18N_KEYS.FirstRunSyncCreateBody),
        look: ConnectButtonLook.NewIdentity,
        run: onConnect,
      }
    }
    return {
      busy,
      label: '',
      detail: '',
      look: ConnectButtonLook.Primary,
      run: onConnect,
    }
  })
</script>

{#snippet reveal(choice: ProviderIdentityChoice)}
  {#if inventory.kind === DriveVaultInventoryKind.Loaded}
    {@const check = inventory.passkeyCheck}
    {#if choice.passkey_check === 'Available'}
      <Button
        variant="plain"
        class="inline-flex min-h-8 max-w-full items-center gap-1.5 rounded-sm text-left text-sm text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-60"
        title={vault.t(I18N_KEYS.ProviderVaultsDeviceHint)}
        data-testid="provider-identity-find-passkey"
        disabled={disabled || workingOn !== ''}
        onclick={() => void checkPasskey(choice)}
      >
        {#if check.kind === DrivePasskeyCheckKind.Checking && check.identityId === choice.identity.identityId}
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
    {#if check.kind === DrivePasskeyCheckKind.NoMatch && check.identityId === choice.identity.identityId}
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
    connect={connectionFor(vault.keyringRecovery.join.identityId)}
  />
{:else if inventory.token !== accessToken || inventory.kind === DriveVaultInventoryKind.Loading}
  <p
    class="flex items-center gap-2 text-[11px] text-muted-foreground"
    role="status"
    data-testid="google-drive-vaults-loading"
  >
    <RefreshCw class="size-3.5 animate-spin" aria-hidden="true" />
    {vault.t(I18N_KEYS.ProviderVaultsLoading)}
  </p>
{:else if driveRecovery && verifiedEmpty}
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
{:else if inventory.kind === DriveVaultInventoryKind.Loaded && inventory.listing.root === 'absent'}
  <p
    class="text-[11px] text-pretty text-muted-foreground"
    data-testid="google-folder-on-connect"
  >
    {vault.t(I18N_KEYS.ProviderVaultsRootAbsent)}
  </p>
{:else if inventory.kind === DriveVaultInventoryKind.Loaded && inventory.listing.root === 'found'}
  {#if choices.isErr()}
    <p class="text-xs text-destructive" role="alert">
      {vault.t(choices.error.translationKey)}
    </p>
  {:else if listedIdentities === 0}
    <p
      class="text-[11px] text-pretty text-muted-foreground"
      data-testid="google-drive-vaults-empty"
    >
      {vault.t(I18N_KEYS.ProviderVaultsRootEmpty)}
    </p>
  {:else}
    {@const compact = { reveal }}
    <div class="w-full max-w-lg space-y-2" data-testid="google-drive-vaults">
      <p class="nk-subpanel-head">
        {vault.t(backupRestore ? I18N_KEYS.ExistingBackupFound : I18N_KEYS.ProviderVaultsListTitle)}
      </p>
      {#if setupMode}
        <SetupIdentityList
          {vault}
          guided={Boolean(backupRestore)}
          choices={choices.value}
          working={workingOn}
          {disabled}
          {compact}
          onContinue={act(FirstRunIdentityAction.Continue)}
          onAskToJoin={act(FirstRunIdentityAction.AskToJoin)}
          onCheck={act(FirstRunIdentityAction.CheckJoin)}
          recovery={{ kind: SetupRecoveryKind.NotOffered }}
        />
      {:else}
        <ProviderIdentityList
          {vault}
          guided={Boolean(backupRestore)}
          choices={choices.value}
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
{/if}
<IdentityJoinKeyGate {vault} onRequested={() => load(accessToken)} />
{#if setupMode && listedIdentities > 0}
  <OptionDivider {vault} />
{/if}
{#if vault.keyringRecovery.kind === KeyringRecoveryKind.None && !driveRecovery}
  {@render connectButton(button)}
{/if}
