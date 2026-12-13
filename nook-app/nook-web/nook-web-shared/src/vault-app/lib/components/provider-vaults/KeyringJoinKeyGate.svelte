<!--
A join that waits for this browser's first protected key. The device
protection gate runs over the page; once a key is unlocked, the join asks
with it, or a recovery passphrase's words are typed next. Dismissing the
gate leaves the join and asks nothing.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import PasskeyAuthOverlay from '$lib/components/PasskeyAuthOverlay.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringJoinWaitKind,
    type WaitingKeyringJoin,
  } from '$lib/vault/keyring-join-wait'
  import {
    localKeyringAction,
    KeyringJoinActions,
    KeyringJoinAsked,
  } from '$lib/vault/keyring-plan-actions'

  let {
    vault,
    onRequested,
  }: {
    vault: VaultState
    /** The request reached the keyring's log: list again. */
    onRequested: () => void | Promise<void>
  } = $props()

  const waitsForDevice = $derived(
    vault.keyringJoin.kind === KeyringJoinWaitKind.Device &&
      !vault.deviceProtectionReady,
  )

  async function resume(wait: WaitingKeyringJoin): Promise<void> {
    const resumed = await new KeyringJoinActions(localKeyringAction(vault)).resume(wait)
    if (resumed.isErr()) {
      vault.errorMsg = resumed.error.message(vault)
      return
    }
    switch (resumed.value) {
      case KeyringJoinAsked.Requested:
        await onRequested()
        return
      case KeyringJoinAsked.RecoveryWordsNext:
      case KeyringJoinAsked.WaitsForDevice:
      case KeyringJoinAsked.WaitsForNewKey:
        return
    }
  }

  $effect(() => {
    const wait = vault.keyringJoin
    switch (wait.kind) {
      case KeyringJoinWaitKind.Idle:
      case KeyringJoinWaitKind.NewKey:
        return
      case KeyringJoinWaitKind.Device:
        if (!vault.deviceProtectionReady || vault.isVerifying) return
        untrack(() => void resume(wait))
    }
  })
</script>

{#if waitsForDevice}
  <!-- Resume the selected join. Loading the old session here replaces the provider draft. -->
  <PasskeyAuthOverlay
    {vault}
    initializeSession={false}
    onDismiss={() => new KeyringJoinActions(localKeyringAction(vault)).cancel()}
  />
{/if}
