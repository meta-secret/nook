<!--
A recovery provider's keyrings, one card each, on a browser with no
keyring in use. Rust decides what each keyring allows: recover it with
its passkey, ask one of its devices to let this browser join, or finish a
join a device approved, or join it with one of its recovery passphrases,
whose words are typed in place of the list. Asking and recovering need
this browser's own protected key, so the device protection gate runs first
when there is none. Each decision is a button that runs at once. A keyring
it brings here keeps this provider, and the page lands on the keyrings page
with it: its vaults come with it and open from its card.
Checking which passkey opens a keyring decrypts in memory and changes
nothing.
-->
<script lang="ts">
  import type { CredentialCheckReport } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ProviderKeyringList from '$lib/components/provider-vaults/ProviderKeyringList.svelte'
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
  import { GuidedCloudInventory } from '$lib/vault/guided-cloud-inventory'
  import { KeyringPages, type AddedKeyring } from '$lib/vault/keyring-pages'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/keyring-join-wait'
  import { FirstRunActions, ProviderFolderBinding } from '$lib/vault/first-run'
  import {
    AccessCheckActions,
    recoveryProviderSource,
  } from '$lib/vault/access-check'

  import type { BackupRestore } from '$lib/vault/first-run'

  let {
    backupRestore = false,
    vault,
    busy,
    onApplied,
  }: {
    backupRestore?: BackupRestore | false
    vault: VaultState
    busy: boolean
    /** After a decision that brought no keyring here, as after asking to
     * join: list the provider's keyrings again. */
    onApplied: () => void | Promise<void>
  } = $props()

  let checks = $state<CredentialCheckReport[]>([])
  const passkeys = $derived(new AccessCheckActions(vault))
  let generation = 0
  $effect(() => {
    void vault.keyringControl.evidenceEpoch
    void vault.remoteVaultChoices
    const actions = passkeys
    return () => {
      generation++
      checks = []
      actions.clearKeyring()
    }
  })
  let checking = $state(false)
  // The decision that runs now: one at a time.
  const running = $derived(vault.keyringControl.recoveryDecision)
  const working = $derived(running.kind === KeyringRunKind.Running)
  // A join waiting for its key keeps the page still: one action at a time.
  const joinIdle = $derived(
    vault.keyringJoin.kind === KeyringJoinWaitKind.Idle,
  )
  const disabled = $derived(busy || checking || working || !joinIdle)

  const choices = $derived.by(() => {
    const request: KeyringChoicesRequest = {
      vaults: vault.remoteVaultChoices.vaults,
      keyrings: vault.remoteVaultChoices.keyrings,
      checks,
      authenticated: vault.isAuthenticated,
    }
    return keyringChoices(request)
  })

  /** One passkey tap: which listed keyring it opens. */
  async function checkPasskey(): Promise<void> {
    checking = true
    checks = []
    const version = generation
    const listing = vault.remoteVaultChoices
    try {
      const result = await passkeys.checkKeyring(recoveryProviderSource(vault))
      if (generation !== version || vault.remoteVaultChoices !== listing) return
      if (result.isErr()) {
        vault.errorMsg = vault.t(result.error.translationKey)
        return
      }
      checks = [result.value]
    } finally {
      checking = false
    }
  }

  /** Run one decision for its keyring, at once. */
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
      // A new key starts its own session. Preserve only the chosen cloud for
      // the join, since that session no longer has the staged provider.
      const draft = vault.providerDraft
      const remote = (entry.decision === 'askToJoin' || entry.decision === 'recoverWithPassphrase')
        && GuidedCloudInventory.readSource(draft)
      const run: KeyringPlanRun = {
        source: remote ? { kind: 'remote', source: remote } : recoveryProviderSource(vault),
        ...(remote ? { guidedDraft: draft } : {}),
        planned: [entry],
      }
      const ran = await new KeyringPlanActions(localKeyringAction(vault)).run(run)
      if (
        entry.decision === 'addToBrowser' &&
        entry.choice.standing.kind === 'openedByPasskey'
      )
        checks = []
      if (ran.isErr()) {
        vault.errorMsg = ran.error.message(vault)
        return
      }
      switch (ran.value.kind) {
        case KeyringPlanOutcomeKind.Applied:
          break
        case KeyringPlanOutcomeKind.AddedBeside: {
          const added: AddedKeyring = {
            keyringId: entry.choice.keyring.keyringId,
            label: new KeyringDecisionText(vault).name(entry.choice),
          }
          await new KeyringPages(vault).keyringAddedBeside(added)
          return
        }
        // A join waits for a fresh key; its ceremony asks, then lists again.
        // Or a recovery passphrase's words are typed next; they open it.
        case KeyringPlanOutcomeKind.WaitsForKey:
        case KeyringPlanOutcomeKind.RecoveryWordsNext:
          return
      }
      // A keyring brought here keeps this provider, with its vaults.
      if (
        entry.decision === 'addToBrowser' ||
        entry.decision === 'finishJoining'
      ) {
        await connect()
        return
      }
    } finally {
      vault.keyringControl.recoveryDecision = { kind: KeyringRunKind.Idle }
    }
    await onApplied()
  }
  /** A keyring recovered or joined here keeps this provider, and the page
   * lands on the keyrings page with it. The location names itself. */
  function connectionFor(keyringId: string): () => Promise<boolean> {
    const restore = backupRestore
    if (!restore)
      return () => new FirstRunActions(vault).connectRecoveredKeyring(ProviderFolderBinding.Named)
    const epoch = vault.sessionEpoch
    const selection: Parameters<BackupRestore>[0] = {
      keyringId,
      current: () => vault.sessionEpoch === epoch,
    }
    return () => restore(selection)
  }
</script>

<section class="grid min-w-0 gap-4" data-testid="remote-vault-choice">
  <KeyringJoinKeyGate {vault} onRequested={onApplied} />
  <div class="space-y-1">
    <p class="text-lg font-semibold leading-tight text-foreground">
      {vault.t(backupRestore ? I18N_KEYS.ExistingBackupFound : I18N_KEYS.FirstRunRestoreChooseVault)}
    </p>
    <p class="text-sm text-pretty text-muted-foreground">
      {#if backupRestore}{vault.t(I18N_KEYS.ExistingBackupFoundHint)}{:else}
        {vault.t(I18N_KEYS.FirstRunKeyringExplanation)} {vault.t(I18N_KEYS.FirstRunRestoreChooseVaultBody)}
      {/if}
    </p>
  </div>
  {#if vault.keyringRecovery.kind === KeyringRecoveryKind.Words}
    <KeyringRecoveryWords
    guided={Boolean(backupRestore)}
      {vault}
      join={vault.keyringRecovery.join}
      connect={connectionFor(vault.keyringRecovery.join.keyringId)}
    />
  {:else if choices.isErr()}
    <p class="text-xs text-destructive" role="alert">
      {vault.t(choices.error.translationKey)}
    </p>
  {:else}
    <ProviderKeyringList
      {vault}
      guided={Boolean(backupRestore)}
      choices={choices.value}
      run={running}
      {disabled}
      {checking}
      onDecide={runDecision}
      onFindPasskey={checkPasskey}
    />
  {/if}
</section>
