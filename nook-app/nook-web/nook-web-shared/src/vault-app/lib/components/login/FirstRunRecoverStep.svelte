<!--
Setup joins a keyring on the sync provider with one of its recovery
passphrases instead of asking its devices. Accepted, this browser's key
joins the keyring and setup ends on it, as after an approved join.
-->
<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { Lock } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import RecoveryWordsForm from '$lib/components/recovery-passphrase/RecoveryWordsForm.svelte'
  import FirstRunBackLink from './FirstRunBackLink.svelte'
  import FirstRunMilestone from './FirstRunMilestone.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import type { KeyringJoinIntent } from '$lib/vault/keyring-join-wait'
  import {
    RecoveryWordsLeaveKind,
    type RecoveryWordsLeave,
  } from '$lib/components/recovery-passphrase/recovery-passphrase-state'

  let {
    vault,
    join,
    continuation,
  }: {
    vault: VaultState
    join: KeyringJoinIntent
    continuation?: {
      connect: () => Promise<boolean>
      leave: () => void
      current: () => boolean
    }
  } = $props()

  const header = WelcomeHeader.current()
  const actions = $derived(new FirstRunActions(vault))
  let working = $state(false)
  const busy = $derived(working || vault.isVerifying)
  // Setup's own Back above the step leaves the words.
  const leave: RecoveryWordsLeave = { kind: RecoveryWordsLeaveKind.Elsewhere }
</script>

<section
  class="setup-page mx-auto grid w-full min-w-0 max-w-md gap-5 pt-3 sm:py-10"
  {@attach header?.attach}
  data-testid="first-run-recover-step"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <FirstRunBackLink
      {vault}
      testId="first-run-recover-back"
      disabled={busy}
      onBack={continuation ? continuation.leave : () => actions.backFromKeyring()}
    />
    <FirstRunMilestone label={vault.t(I18N_KEYS.FirstRunKeyringChosen)} />
  </div>

  <div class="space-y-2">
    <h1
      class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
    >
      {vault.t(I18N_KEYS.RecoveryPassphraseRecoverTitle)}
    </h1>
    <p class="text-base text-pretty text-muted-foreground">
      {vault.t(I18N_KEYS.RecoveryPassphraseRecoverBody)}
    </p>
  </div>

  <div class="flex min-w-0 items-center gap-3 rounded-lg bg-card px-4 py-3">
    <span class="shrink-0 text-[var(--success)]" aria-hidden="true">
      <Lock class="size-5" />
    </span>
    <p
      class="min-w-0 flex-1 [overflow-wrap:anywhere] text-base font-semibold text-foreground"
      data-testid="first-run-recover-keyring"
    >
      {join.label}
    </p>
  </div>

  <RecoveryWordsForm
    {vault}
    {join}
    connect={continuation ? continuation.connect : () => actions.connectProvider()}
    {...continuation ? { current: continuation.current } : {}}
    {leave}
    bind:working
  />
</section>
