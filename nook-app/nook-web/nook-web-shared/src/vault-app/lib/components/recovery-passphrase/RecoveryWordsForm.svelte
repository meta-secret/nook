<!--
The words of one of a keyring's recovery passphrases, typed to join it.
The passphrases are listed by the labels in the keyring's log; the words
typed for the one picked go to Rust, which says which words it refused.
Accepted, this browser's key joins the keyring, and the page connects its
sync provider its own way.
-->
<script lang="ts">
  import { onMount } from 'svelte'
  import { RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { ChoiceChips, type ChoiceChip } from '$lib/components/ui/choice-chips'
  import RecoveryWordsInput from '$lib/components/recovery-passphrase/RecoveryWordsInput.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    FirstRunRecovery,
    type FirstRunRecoveryAttempt,
  } from '$lib/vault/first-run-recovery'
  import type { KeyringActionScope } from '$lib/vault/keyring-plan-actions'
  import type { KeyringJoinIntent } from '$lib/vault/keyring-join-wait'
  import {
    RecoveryWordsOutcomeKind,
    RecoveryWordsPurpose,
    RecoveryWordsSlipKind,
    type RecoveryWordsSlip,
  } from '$lib/vault/recovery-words'
  import {
    RecoveryListKind,
    recoveryList,
    type RecoveryList,
  } from '$lib/components/login/first-run-recover-state'
  import {
    RecoveryWordsLeaveKind,
    type RecoveryWordsLeave,
  } from '$lib/components/recovery-passphrase/recovery-passphrase-state'

  let {
    vault,
    join,
    connect,
    leave,
    current = () => true,
    working = $bindable(false),
    beginRecovery,
  }: {
    vault: VaultState
    join: KeyringJoinIntent
    /** Connects the keyring's sync provider once the words let this
     * browser in; true when it connected. */
    connect: () => Promise<boolean>
    /** How the user leaves the words without recovering. */
    leave: RecoveryWordsLeave
    /** An optional guided request can end while the native call runs. */
    current?: () => boolean
    /** True while the words are checked and the keyring set up. */
    working: boolean
    /** Keep the owning guided action registered until this attempt actually settles. */
    beginRecovery?: () => () => void
  } = $props()

  const recovery = $derived.by(() => {
    const scope: KeyringActionScope = { vault, current }
    return new FirstRunRecovery(scope)
  })
  let list = $state.raw<RecoveryList>({ kind: RecoveryListKind.Loading })
  let typed = $state('')
  let slip = $state<RecoveryWordsSlip>({ kind: RecoveryWordsSlipKind.Clear })

  const passphrases = $derived(
    list.kind === RecoveryListKind.Ready ? list.passphrases : [],
  )
  const choices = $derived(
    passphrases.map((passphrase): ChoiceChip => ({
      value: passphrase.id,
      label: passphrase.label,
    })),
  )
  const busy = $derived(working || vault.isVerifying)

  async function load(): Promise<void> {
    list = { kind: RecoveryListKind.Loading }
    const read = await recovery.passphrases(join)
    if (current && !current()) return
    if (read.isErr()) {
      list = {
        kind: RecoveryListKind.Failed,
        message: read.error.message(vault),
      }
      return
    }
    list = recoveryList(read.value)
  }

  onMount(() => {
    void load()
  })

  function pick(id: string): void {
    switch (list.kind) {
      case RecoveryListKind.Ready:
        list = { ...list, picked: id }
        break
      case RecoveryListKind.Loading:
      case RecoveryListKind.None:
      case RecoveryListKind.Failed:
        return
    }
    slip = { kind: RecoveryWordsSlipKind.Clear }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    switch (list.kind) {
      case RecoveryListKind.Ready:
        return recoverWith(list.picked)
      case RecoveryListKind.Loading:
      case RecoveryListKind.None:
      case RecoveryListKind.Failed:
        return
    }
  }

  async function recoverWith(picked: string): Promise<void> {
    if (working) return
    working = true
    const finishRecovery = beginRecovery?.()
    vault.errorMsg = ''
    try {
      const attempt: FirstRunRecoveryAttempt = {
        join,
        recoveryId: picked,
        words: typed,
        connect,
      }
      const recovered = await recovery.recover(attempt)
      if (current && !current()) return
      if (recovered.isErr()) {
        vault.errorMsg = recovered.error.message(vault)
        return
      }
      switch (recovered.value.kind) {
        case RecoveryWordsOutcomeKind.Refused:
          slip = {
            kind: RecoveryWordsSlipKind.Refused,
            refusal: recovered.value.refusal,
          }
          return
        case RecoveryWordsOutcomeKind.Accepted:
          typed = ''
      }
    } finally {
      finishRecovery?.()
      working = false
    }
  }
</script>

{#if list.kind === RecoveryListKind.Loading}
  <p
    class="flex items-center gap-2 text-xs text-muted-foreground"
    role="status"
    data-testid="first-run-recover-loading"
  >
    <RefreshCw class="size-3.5 animate-spin" aria-hidden="true" />
    {vault.t(I18N_KEYS.RecoveryPassphraseRecoverLoading)}
  </p>
{:else if list.kind === RecoveryListKind.Failed}
  <div class="grid gap-3" role="alert">
    <p class="text-sm text-destructive" data-testid="first-run-recover-failed">
      {list.message}
    </p>
    <Button
      type="button"
      size="sm"
      variant="outline"
      class="justify-self-start"
      onclick={() => void load()}
    >
      {vault.t(I18N_KEYS.DevicesAccessTryAgain)}
    </Button>
  </div>
{:else if list.kind === RecoveryListKind.None}
  <p class="text-sm text-muted-foreground" data-testid="first-run-recover-none">
    {vault.t(I18N_KEYS.RecoveryPassphraseRecoverNone)}
  </p>
{:else}
  <form class="grid min-w-0 gap-4" onsubmit={(event) => void submit(event)}>
    {#if passphrases.length > 1}
      <div class="grid gap-2">
        <p class="nk-label">
          {vault.t(I18N_KEYS.RecoveryPassphraseRecoverChoose)}
        </p>
        <ChoiceChips
          label={vault.t(I18N_KEYS.RecoveryPassphraseRecoverChoose)}
          {choices}
          value={list.picked}
          disabled={busy}
          testid="first-run-recover-passphrase"
          onpick={pick}
        />
      </div>
    {:else}
      {#each passphrases as passphrase (passphrase.id)}
        <div class="grid gap-1">
          <p class="nk-label">
            {vault.t(I18N_KEYS.RecoveryPassphraseRecoverChoose)}
          </p>
          <p class="nk-spec" data-testid="first-run-recover-passphrase-label">
            {passphrase.label}
          </p>
        </div>
      {/each}
    {/if}
    <RecoveryWordsInput
      {vault}
      id="first-run-recover-words"
      bind:value={typed}
      {slip}
      purpose={RecoveryWordsPurpose.Recover}
      disabled={busy}
      testId="first-run-recover-words"
      onedit={() => (slip = { kind: RecoveryWordsSlipKind.Clear })}
    />
    <div class="flex flex-wrap items-center gap-2">
      <Button
        type="submit"
        class="h-auto min-h-12 w-full whitespace-normal py-2 sm:w-auto"
        data-testid="first-run-recover-submit"
        disabled={busy}
      >
        {#if working}
          <RefreshCw class="size-4 animate-spin" aria-hidden="true" />
          {vault.t(I18N_KEYS.RecoveryPassphraseRecoverSubmitting)}
        {:else}
          {vault.t(I18N_KEYS.RecoveryPassphraseRecoverSubmit)}
        {/if}
      </Button>
      {#if leave.kind === RecoveryWordsLeaveKind.Beside}
        {@const onLeave = leave.onLeave}
        <Button
          type="button"
          variant="ghost"
          class="h-auto min-h-11 whitespace-normal"
          data-testid="recover-words-leave"
          disabled={busy}
          onclick={onLeave}
        >
          {vault.t(I18N_KEYS.RecoveryPassphraseRecoverOtherWay)}
        </Button>
      {/if}
    </div>
  </form>
{/if}
