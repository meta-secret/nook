<script lang="ts">
  import { ChevronRight, Cloud, Link } from '@lucide/svelte'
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
</script>

<section
  class="returning"
  data-testid="returning-vault-routes"
  aria-labelledby="returning-user-heading"
>
  <ReceiverSetupGuide {vault} stage={ReceiverStage.Connect}>
    <div class="setup-dock-row">
      <SetupDockBack
        testId="returning-back"
        label={vault.t(I18N_KEYS.FirstRunBack)}
        {onBack}
      />
      <div class="setup-dock-context">
        <h2 id="returning-user-heading" tabindex="-1">
          {vault.t(I18N_KEYS.FirstRunReturning)}
        </h2>
      </div>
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
    </div>
  </ReceiverSetupGuide>
</section>

<style>
  .returning {
    width: min(100%, 44rem);
    margin-inline: auto;
    padding-block: clamp(0.75rem, 2vw, 1.25rem) 2rem;
  }
  .journey {
    display: grid;
    min-width: 0;
  }
  .route {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.9rem;
    min-height: 44px;
    padding: 0.55rem 0;
    text-align: start;
    color: var(--setup-quiet);
  }
  .route + .route {
    border-top: 1px solid var(--setup-rule);
  }
  .route:hover,
  .route:focus-visible {
    background: var(--setup-action);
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
