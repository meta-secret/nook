<!--
A recovery provider's identities, one card each, on a browser with no
identity in use. Rust decides what each identity allows: recover it with
its passkey, ask one of its devices to let this browser join, or finish a
join a device approved, or join it with one of its recovery passphrases,
whose words are typed in place of the list. Asking and recovering need
this browser's own protected key, so the device protection gate runs first
when there is none. Each decision is a button that runs at once. A keyring
it brings here keeps this provider, and the page lands on the keyrings page
with it: its vaults come with it and open from its card.
Checking which passkey opens an identity decrypts in memory and changes
nothing.
-->
<script lang="ts">
  import type { CredentialCheckReport } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ProviderIdentityList from '$lib/components/provider-vaults/ProviderIdentityList.svelte'
  import {
    IdentityDecisionText,
    IdentityRunKind,
    identityChoices,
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
  import { GuidedCloudInventory } from '$lib/vault/guided-cloud-inventory'
  import { IdentityPages, type AddedKeyring } from '$lib/vault/identity-pages'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityJoinWaitKind,
    KeyringRecoveryKind,
  } from '$lib/vault/identity-join-wait'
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
    void vault.identityControl.evidenceEpoch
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
  const running = $derived(vault.identityControl.recoveryDecision)
  const working = $derived(running.kind === IdentityRunKind.Running)
  // A join waiting for its key keeps the page still: one action at a time.
  const joinIdle = $derived(
    vault.identityJoin.kind === IdentityJoinWaitKind.Idle,
  )
  const disabled = $derived(busy || checking || working || !joinIdle)

  const choices = $derived.by(() => {
    const request: IdentityChoicesRequest = {
      vaults: vault.remoteVaultChoices.vaults,
      identities: vault.remoteVaultChoices.identities,
      checks,
      authenticated: vault.isAuthenticated,
    }
    return identityChoices(request)
  })

  /** One passkey tap: which listed identity it opens. */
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
    const connect = connectionFor(entry.choice.identity.identityId)
    vault.identityControl.recoveryDecision = {
      kind: IdentityRunKind.Running,
      pick: {
        identityId: entry.choice.identity.identityId,
        decision: entry.decision,
      },
    }
    try {
      // A new key starts its own session. Preserve only the chosen cloud for
      // the join, since that session no longer has the staged provider.
      const draft = vault.providerDraft
      const remote = (entry.decision === 'askToJoin' || entry.decision === 'recoverWithPassphrase')
        && GuidedCloudInventory.readSource(draft)
      const run: IdentityPlanRun = {
        source: remote ? { kind: 'remote', source: remote } : recoveryProviderSource(vault),
        ...(remote ? { guidedDraft: draft } : {}),
        planned: [entry],
      }
      const ran = await new IdentityPlanActions(localIdentityAction(vault)).run(run)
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
        case IdentityPlanOutcomeKind.Applied:
          break
        case IdentityPlanOutcomeKind.AddedBeside: {
          const added: AddedKeyring = {
            identityId: entry.choice.identity.identityId,
            label: new IdentityDecisionText(vault).name(entry.choice),
          }
          await new IdentityPages(vault).keyringAddedBeside(added)
          return
        }
        // A join waits for a fresh key; its ceremony asks, then lists again.
        // Or a recovery passphrase's words are typed next; they open it.
        case IdentityPlanOutcomeKind.WaitsForKey:
        case IdentityPlanOutcomeKind.RecoveryWordsNext:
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
      vault.identityControl.recoveryDecision = { kind: IdentityRunKind.Idle }
    }
    await onApplied()
  }
  /** A keyring recovered or joined here keeps this provider, and the page
   * lands on the keyrings page with it. The location names itself. */
  function connectionFor(identityId: string): () => Promise<boolean> {
    const restore = backupRestore
    if (!restore)
      return () => new FirstRunActions(vault).connectRecoveredKeyring(ProviderFolderBinding.Named)
    const epoch = vault.sessionEpoch
    const selection: Parameters<BackupRestore>[0] = {
      identityId,
      current: () => vault.sessionEpoch === epoch,
    }
    return () => restore(selection)
  }
</script>

<section class="grid gap-3" data-testid="remote-vault-choice">
  <IdentityJoinKeyGate {vault} onRequested={onApplied} />
  <div class="space-y-1">
    <p class="text-sm font-medium text-foreground">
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
      connect={connectionFor(vault.keyringRecovery.join.identityId)}
    />
  {:else if choices.isErr()}
    <p class="text-xs text-destructive" role="alert">
      {vault.t(choices.error.translationKey)}
    </p>
  {:else}
    <ProviderIdentityList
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
