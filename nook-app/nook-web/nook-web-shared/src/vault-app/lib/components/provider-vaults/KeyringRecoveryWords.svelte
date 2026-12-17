<!--
A keyring listed on a sync provider, recovered with one of its recovery
passphrases: this browser's fresh key exists, so its words are typed here
in place of the list. Accepted, the page connects the provider its own way;
choosing another way returns to the list and joins nothing.
-->
<script lang="ts">
  import { onDestroy } from 'svelte'
  import { KeyringRunKind } from './keyring-plan.svelte'
  import { Lock } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import RecoveryWordsForm from '$lib/components/recovery-passphrase/RecoveryWordsForm.svelte'
  import {
    RecoveryWordsLeaveKind,
    type RecoveryWordsLeave,
  } from '$lib/components/recovery-passphrase/recovery-passphrase-state'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringRecoveryKind,
    type KeyringJoinIntent,
  } from '$lib/vault/keyring-join-wait'

  let {
    vault,
    join,
    connect,
    guided = false,
    current = () => true,
  }: {
    vault: VaultState
    guided?: boolean
    current?: () => boolean
    join: KeyringJoinIntent
    /** Connects the sync provider once the words let this browser in;
     * true when it connected. */
    connect: () => Promise<boolean>
  } = $props()

  let working = $state(false)
  function beginRecovery(): () => void {
    const control = vault.keyringControl
    control.recoveryDecision = {
      kind: KeyringRunKind.Running,
      pick: { keyringId: join.keyringId, decision: 'recoverWithPassphrase' },
    }
    const owned = control.recoveryDecision
    // Admission replaces this form before the async native action returns.
    return () => {
      if (control.recoveryDecision === owned)
        control.recoveryDecision = { kind: KeyringRunKind.Idle }
    }
  }

  const leave: RecoveryWordsLeave = {
    kind: RecoveryWordsLeaveKind.Beside,
    onLeave: () => {
      vault.keyringRecovery = { kind: KeyringRecoveryKind.None }
    },
  }

  // Leaving the page leaves the recovery: the list shows when it returns.
  onDestroy(() => {
    vault.keyringRecovery = { kind: KeyringRecoveryKind.None }
  })
</script>

<section class="grid min-w-0 gap-4" data-testid="keyring-recovery-words">
  <div class="space-y-1">
    <p class="text-base font-semibold text-foreground">
      {vault.t(I18N_KEYS.RecoveryPassphraseRecoverTitle)}
    </p>
    <p class="text-sm text-pretty text-muted-foreground">
      {vault.t(I18N_KEYS.RecoveryPassphraseRecoverBody)}
    </p>
  </div>
  <div class="flex min-w-0 items-center gap-3 rounded-[var(--button-radius-compact)] bg-card px-4 py-3">
    <span class="shrink-0 text-foreground" aria-hidden="true">
      <Lock class="size-5" />
    </span>
    <p
      class="min-w-0 flex-1 [overflow-wrap:anywhere] text-base font-semibold text-foreground"
      data-testid="keyring-recovery-keyring"
    >
      {join.label}
    </p>
  </div>
  <RecoveryWordsForm
    {vault}
    {join}
    {connect}
    {leave}
    {current}
    bind:working
    {...guided ? { beginRecovery } : {}}
  />
</section>
