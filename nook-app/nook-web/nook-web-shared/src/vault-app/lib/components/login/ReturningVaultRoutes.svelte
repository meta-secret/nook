<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { ChevronRight, Cloud, Link } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    isBusy,
    onInvite,
    onRecover,
  }: {
    vault: VaultState
    isBusy: boolean
    onInvite?: () => void
    onRecover: () => void
  } = $props()
</script>

<section
  class="returning"
  data-testid="returning-vault-routes"
  aria-label={vault.t(I18N_KEYS.FirstRunExistingVault)}
>
  <div class="journey" data-testid="login-paths">
    {#if onInvite}
      <Button
        variant="plain"
        id="welcome-invite-route"
        class="route"
        disabled={isBusy}
        data-testid="login-join-keyring-btn"
        onclick={onInvite}
      >
        <Link class="size-5" aria-hidden="true" />
        <span>{vault.t(I18N_KEYS.FirstRunPathAddDevice)}</span>
        <ChevronRight class="ms-auto size-4" aria-hidden="true" />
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
      <ChevronRight class="ms-auto size-4" aria-hidden="true" />
    </Button>
  </div>
</section>

<style>
  .journey {
    display: grid;
    background: color-mix(in srgb, var(--muted) 30%, transparent);
  }
  .journey > :global(.route) {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    min-width: 0;
    min-height: 3.375rem;
    padding: 0.625rem 0.875rem;
    border-top: 1px solid var(--border);
    text-align: start;
    color: var(--setup-ink);
    font-size: 1rem;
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
    outline-offset: -2px;
  }
  .journey > :global(.route:disabled) {
    opacity: 0.55;
  }
</style>
