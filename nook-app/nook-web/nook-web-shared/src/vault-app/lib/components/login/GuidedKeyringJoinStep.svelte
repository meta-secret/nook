<script lang="ts">
  import { onDestroy } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { GuidedKeyringJoin } from '$lib/vault/identity-join-wait'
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
      if (step.phase === 'request') await actions.request(step)
      else if (step.phase === 'admitted') await actions.save(step)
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
</script>

<svelte:window onpopstate={dismiss} />
{#if step.phase === 'waiting'}
  <FirstRunJoinStep
    {vault}
    continuation={{
      label: step.join.label,
      check: () => actions.check(step),
      leave: () => actions.leave(),
    }}
  />
{:else if step.phase === 'words'}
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
    class="mx-auto grid w-full max-w-md gap-5 py-6 sm:py-10"
    data-testid="guided-keyring-continuation"
  >
    <FirstRunBackLink
      {vault}
      testId="first-run-join-back"
      onBack={() => actions.leave()}
      disabled={working || step.phase === 'saving' || step.phase === 'sending'}
    />
    <h1 class="text-2xl font-semibold">{step.join.label}</h1>
    {#if step.phase === 'sending'}
      <p role="status">{vault.t(I18N_KEYS.CommonConnecting)}</p>
    {:else if step.phase === 'admitted' || step.phase === 'saving'}
      <p role="status">{vault.t(I18N_KEYS.CloudInventoryAdmitted)}</p>
    {/if}
    {#if step.phase === 'admitted' || step.phase === 'request'}
      <Button
        type="button"
        disabled={working}
        onclick={() => void retry()}
        data-testid="guided-keyring-retry"
      >
        {vault.t(
          step.phase === 'admitted'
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
