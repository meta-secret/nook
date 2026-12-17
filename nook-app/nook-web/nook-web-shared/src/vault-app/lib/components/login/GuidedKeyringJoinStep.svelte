<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { onDestroy } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    GuidedKeyringJoinPhase,
    type GuidedKeyringJoin,
  } from '$lib/vault/keyring-join-wait'
  import { GuidedKeyringJoinActions } from '$lib/vault/guided-keyring-join'
  import { Button } from '$lib/components/ui/button'
  import FirstRunJoinStep from './FirstRunJoinStep.svelte'
  import FirstRunRecoverStep from './FirstRunRecoverStep.svelte'
  import FirstRunBackLink from './FirstRunBackLink.svelte'

  let { vault, step }: { vault: VaultState; step: GuidedKeyringJoin } = $props()
  const actions = $derived(new GuidedKeyringJoinActions(vault))
  let working = $state(false)

  async function retry(): Promise<void> {
    if (working) return
    working = true
    try {
      if (step.phase === GuidedKeyringJoinPhase.Request)
        await actions.request(step)
      else if (step.phase === GuidedKeyringJoinPhase.Admitted)
        await actions.save(step)
    } finally {
      working = false
    }
  }

  function dismiss(): void {
    // A committed navigation or a different session may already have
    // replaced this page. It never owns that later request.
    if (vault.guidedKeyringJoin && vault.guidedKeyringJoin.join === step.join)
      vault.guidedKeyringJoin = false
  }

  onDestroy(dismiss)
  const header = WelcomeHeader.current()
</script>

<svelte:window onpopstate={dismiss} />
{#if step.phase === GuidedKeyringJoinPhase.Waiting}
  <FirstRunJoinStep
    {vault}
    continuation={{
      label: step.join.label,
      check: () => actions.check(step),
      leave: () => actions.leave(),
    }}
  />
{:else if step.phase === GuidedKeyringJoinPhase.Words}
  <FirstRunRecoverStep
    {vault}
    join={step.join}
    continuation={{
      current: () => actions.current(step),
      connect: () => actions.admitted(step),
      leave: () => actions.leave(),
    }}
  />
{:else}
  <section
    {@attach header?.attach}
    class="setup-page mx-auto grid w-full max-w-md gap-5 pt-4 sm:py-10"
    data-testid="guided-keyring-continuation"
  >
    <FirstRunBackLink
      {vault}
      testId="first-run-join-back"
      onBack={() => actions.leave()}
      disabled={working ||
        step.phase === GuidedKeyringJoinPhase.Saving ||
        step.phase === GuidedKeyringJoinPhase.Sending}
    />
    <h1 class="text-2xl font-semibold [overflow-wrap:anywhere]">{step.join.label}</h1>
    {#if step.phase === GuidedKeyringJoinPhase.Sending}
      <p role="status">{vault.t(I18N_KEYS.CommonConnecting)}</p>
    {:else if step.phase === GuidedKeyringJoinPhase.Admitted || step.phase === GuidedKeyringJoinPhase.Saving}
      <p role="status">{vault.t(I18N_KEYS.CloudInventoryAdmitted)}</p>
    {/if}
    {#if step.phase === GuidedKeyringJoinPhase.Admitted || step.phase === GuidedKeyringJoinPhase.Request}
      <Button
        type="button"
        class="min-h-12 w-full max-sm:mt-auto"
        disabled={working}
        onclick={() => void retry()}
        data-testid="guided-keyring-retry"
      >
        {vault.t(
          step.phase === GuidedKeyringJoinPhase.Admitted
            ? I18N_KEYS.CloudInventoryRetryConnection
            : I18N_KEYS.DevicesAccessTryAgain,
        )}
      </Button>
    {/if}
  </section>
{/if}
{#if vault.errorMsg}
  <p
    class="mx-auto mt-4 w-full max-w-md text-sm text-destructive"
    role="alert"
    data-testid="guided-keyring-error"
  >
    {vault.errorMsg}
  </p>
{/if}
