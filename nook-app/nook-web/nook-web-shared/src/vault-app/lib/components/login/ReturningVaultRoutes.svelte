<script lang="ts">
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

<section class="returning" aria-labelledby="returning-user-heading">
  <h2 id="returning-user-heading">{vault.t(I18N_KEYS.FirstRunReturning)}</h2>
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
        <span class="route-copy">
          <strong id="return-invite-title"
            >{vault.t(I18N_KEYS.FirstRunPathAddDevice)}</strong
          >
          <span id="return-invite-source"
            >{vault.t(I18N_KEYS.FirstRunInviteSource)}</span
          >
        </span>
      </button>
    {/if}
    <button
      type="button"
      class="route"
      disabled={isBusy}
      aria-labelledby="return-backup-title"
      aria-describedby="return-backup-access"
      data-testid="login-connect-storage-btn"
      onclick={onRecover}
    >
      <span class="route-copy">
        <strong id="return-backup-title"
          >{vault.t(I18N_KEYS.FirstRunPathRecover)}</strong
        >
        <span id="return-backup-access"
          >{vault.t(I18N_KEYS.FirstRunBackupAccess)}</span
        >
      </span>
    </button>
  </div>
</section>

<style>
  .returning {
    margin-top: 1.75rem;
    padding-block: 1rem;
    border-block: 1px solid var(--border);
  }
  h2 {
    margin: 0 0 0.35rem;
    font-size: 0.875rem;
    font-weight: 600;
  }
  .journey {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 2rem;
  }
  .route {
    display: block;
    min-height: 2.75rem;
    text-align: start;
  }
  .route-copy {
    display: grid;
    gap: 0.1rem;
    font-size: 0.8125rem;
    color: var(--muted-foreground);
  }
  strong {
    color: var(--foreground);
    font-weight: 500;
    text-decoration: underline;
    text-underline-offset: 0.22em;
  }
  .route:disabled {
    opacity: 0.55;
  }
</style>
