<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Cloud, Link } from '@lucide/svelte'
  import ReceiverSetupGuide from '../join/ReceiverSetupGuide.svelte'
  import { ReceiverStage } from '../join/receiver-stage'
  import SetupDockBack from './SetupDockBack.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    isBusy,
    onInvite,
    onRecover,
    onBack,
  }: {
    vault: VaultState
    isBusy: boolean
    onInvite?: () => void
    onRecover: () => void
    onBack: () => void
  } = $props()
  let region: HTMLElement

  function escape(event: KeyboardEvent): void {
    if (
      event.key === 'Escape' &&
      !event.defaultPrevented &&
      event.target instanceof Node &&
      region.contains(event.target)
    ) {
      event.preventDefault()
      onBack()
    }
  }
</script>

<svelte:window onkeydown={escape} />

<section
  bind:this={region}
  class="returning"
  data-testid="returning-vault-routes"
  aria-labelledby="returning-user-heading"
>
  <ReceiverSetupGuide {vault} stage={ReceiverStage.Connect}>
    {#snippet navigation()}
      <SetupDockBack
        testId="returning-back"
        label={vault.t(I18N_KEYS.FirstRunBack)}
        {onBack}
      />
    {/snippet}

    <div class="journey" data-testid="login-paths">
      {#if onInvite}
        <Button
          variant="plain"
          id="welcome-invite-route"
          class="route"
          disabled={isBusy}
          data-testid="login-join-identity-btn"
          onclick={onInvite}
        >
          <Link class="size-5" aria-hidden="true" />
          <span>{vault.t(I18N_KEYS.FirstRunPathAddDevice)}</span>
        </Button>
      {/if}
      <Button
        variant="plain"
        class="route"
        id="welcome-backup-route"
        disabled={isBusy}
        data-testid="login-connect-storage-btn"
        onclick={onRecover}
      >
        <Cloud class="size-5" aria-hidden="true" />
        <span>{vault.t(I18N_KEYS.FirstRunPathRecover)}</span>
      </Button>
    </div>
  </ReceiverSetupGuide>
</section>

<style>
  .returning {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-bottom: 2rem;
  }
  .journey {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
    gap: 0.25rem 1rem;
  }
  .journey > :global(.route) {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    min-width: 0;
    min-height: 44px;
    padding: 0.55rem 0.65rem;
    border: 1px solid var(--input);
    text-align: start;
    color: var(--setup-ink);
    font-size: 0.9375rem;
    font-weight: 560;
    line-height: 1.35;
  }
  .journey > :global(.route) :global(svg) {
    flex: none;
    color: var(--setup-quiet);
  }
  .journey > :global(.route:hover) {
    background: var(--setup-action);
  }
  .journey > :global(.route:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .journey > :global(.route:disabled) {
    opacity: 0.55;
  }
</style>
