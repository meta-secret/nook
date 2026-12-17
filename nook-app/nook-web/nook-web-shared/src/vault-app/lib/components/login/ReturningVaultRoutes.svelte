<script lang="ts">
  import WelcomeActionCard from './WelcomeActionCard.svelte'
  import { Cloud, Link } from '@lucide/svelte'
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
  <div class="grid gap-3" data-testid="login-paths">
    {#if onInvite}
      <WelcomeActionCard
        id="welcome-invite-route"
        testId="login-join-keyring-btn"
        title={vault.t(I18N_KEYS.FirstRunPathAddDevice)}
        hint={vault.t(I18N_KEYS.FirstRunInvitationHint)}
        disabled={isBusy}
        onclick={onInvite}
      >
        <Link size={22} />
      </WelcomeActionCard>
    {/if}
    <WelcomeActionCard
      id="welcome-backup-route"
      testId="login-connect-storage-btn"
      title={vault.t(I18N_KEYS.FirstRunPathRecover)}
      hint={vault.t(I18N_KEYS.FirstRunBackupHint)}
      disabled={isBusy}
      onclick={onRecover}
    >
      <Cloud size={22} />
    </WelcomeActionCard>
  </div>
</section>
