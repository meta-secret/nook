<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { LoginAccessKind, LoginSetupPurpose, type LoginAccessSheet } from './login-access'
  import SetupDockBack from './SetupDockBack.svelte'

  let {
    vault,
    framed,
    access,
    onBack,
  }: {
    vault: VaultState
    framed: boolean
    access: LoginAccessSheet
    onBack: () => void
  } = $props()
</script>

<header
  class="grid min-w-0 gap-3 {framed
    ? 'px-5 pt-5 sm:px-6'
    : ''}"
>
  {#if access.kind === LoginAccessKind.Recovery}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="login-back-to-get-started"
      {onBack}
    />
  {/if}
  <div class="min-w-0 flex-1 space-y-1">
    <h2
      id="login-access-heading"
      tabindex="-1"
      class="text-lg font-semibold tracking-tight text-foreground"
    >
      {#if access.kind === LoginAccessKind.Ceremony}
        {vault.t(I18N_KEYS.LoginUnlockVault)}
      {:else if access.kind === LoginAccessKind.Setup}
        {#if access.purpose === LoginSetupPurpose.DriveRecovery}
          {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
        {:else}
          {@const title: Parameters<typeof vault.t>[0] = {
            key: I18N_KEYS.OnboardingConnectTo,
            replacements: { provider: access.name },
          }}
          {vault.t(title)}
        {/if}
      {:else if vault.keyringRecoveryActive}
        {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
      {:else}
        {vault.t(I18N_KEYS.OnboardingSetupStorage)}
      {/if}
    </h2>
    {#if access.kind === LoginAccessKind.Setup}
      {#if access.provider === 'github'}
        <p class="text-sm text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.OnboardingGithubDescription)}
        </p>
      {:else if access.provider === 'oauth-file' && access.purpose === LoginSetupPurpose.Connect}
        <p class="text-sm text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.AuthStorageSyncSetupDesc)}
        </p>
      {:else if access.provider === 'local' || access.provider === 'local-folder'}
        <p class="text-sm text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.OnboardingLocalDescription)}
        </p>
      {/if}
    {/if}
  </div>
</header>
