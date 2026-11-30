<script lang="ts">
  import { ArrowLeft, ChevronRight, Cloud, Link } from '@lucide/svelte'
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
</script>

<section
  class="returning device-setup-layout"
  aria-labelledby="returning-user-heading"
  data-testid="returning-vault-routes"
>
  <button
    type="button"
    class="back"
    data-testid="returning-back"
    onclick={onBack}
  >
    <ArrowLeft aria-hidden="true" class="size-4" />
    {vault.t(I18N_KEYS.FirstRunBack)}
  </button>
  <h1 id="returning-user-heading" tabindex="-1">
    {vault.t(I18N_KEYS.FirstRunReturning)}
  </h1>
  <div class="journey" data-testid="login-paths">
    {#if onInvite}
      <button
        type="button"
        id="welcome-invite-route"
        class="route"
        disabled={isBusy}
        aria-labelledby="return-invite-title"
        aria-describedby="return-invite-source"
        data-testid="login-join-identity-btn"
        onclick={onInvite}
      >
        <Link class="size-5" aria-hidden="true" />
        <span class="route-copy">
          <strong id="return-invite-title"
            >{vault.t(I18N_KEYS.FirstRunPathAddDevice)}</strong
          >
          <span id="return-invite-source"
            >{vault.t(I18N_KEYS.FirstRunInviteSource)}</span
          >
        </span>
        <ChevronRight class="size-4" aria-hidden="true" />
      </button>
    {/if}
    <button
      type="button"
      class="route"
      id="welcome-backup-route"
      disabled={isBusy}
      aria-labelledby="return-backup-title"
      aria-describedby="return-backup-access"
      data-testid="login-connect-storage-btn"
      onclick={onRecover}
    >
      <Cloud class="size-5" aria-hidden="true" />
      <span class="route-copy">
        <strong id="return-backup-title"
          >{vault.t(I18N_KEYS.FirstRunPathRecover)}</strong
        >
        <span id="return-backup-access"
          >{vault.t(I18N_KEYS.FirstRunBackupAccess)}</span
        >
      </span>
      <ChevronRight class="size-4" aria-hidden="true" />
    </button>
  </div>
</section>

<style>
  .returning {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-block: clamp(0.75rem, 2vw, 1.25rem) 2rem;
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
    color: var(--setup-quiet);
    font-size: 0.875rem;
  }
  h1 {
    margin-block: 0.75rem 1.5rem;
    font-size: clamp(1.6rem, 5vw, 2.5rem);
    line-height: 1.1;
    letter-spacing: -0.045em;
    font-weight: 600;
    text-wrap: balance;
  }
  h1:focus-visible {
    outline: none;
    border-inline-start: 2px solid var(--setup-ink);
    padding-inline-start: 0.5rem;
    margin-inline-start: calc(-0.5rem - 2px);
  }
  .journey {
    display: grid;
    border-top: 1px solid var(--setup-rule);
  }
  .route {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.9rem;
    padding: 1rem 0.5rem;
    border-bottom: 1px solid var(--setup-rule);
    text-align: start;
    color: var(--setup-quiet);
  }
  .route:hover,
  .route:focus-visible {
    background: var(--setup-action);
    color: var(--setup-ink);
  }
  .back:hover,
  .back:focus-visible {
    color: var(--setup-ink);
  }
  .route-copy {
    display: grid;
    gap: 0.2rem;
    font-size: 0.875rem;
  }
  strong {
    color: var(--setup-ink);
    font-weight: 600;
    font-size: 1rem;
  }
  .route:disabled {
    opacity: 0.55;
  }
</style>
