<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { ProviderKind } from '$lib/auth/providers'
  import BackButton from '../workspace/BackButton.svelte'

  let {
    vault, framed, showProviderSetup, showSetup, addProviderOpen, showSentinelCeremony,
    driveRecovery, isUnlocking, setupType, setupProviderName, onBack,
  }: {
    vault: VaultState
    framed: boolean
    showProviderSetup: boolean
    showSetup: boolean
    addProviderOpen: boolean
    showSentinelCeremony: boolean
    driveRecovery: boolean
    isUnlocking: boolean
    setupType: ProviderKind['type'] | false
    setupProviderName: string
    onBack: () => void
  } = $props()
</script>

<header
      class="flex items-center gap-3 border-b border-border pb-4 {framed
        ? 'px-5 pt-5 sm:px-6'
        : ''}"
    >
      <!-- Recovery opened from the first screen goes back from its title. -->
      {#if showProviderSetup && !showSetup && !addProviderOpen}
        <BackButton
          label={vault.t(I18N_KEYS.FirstRunBack)}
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
          {#if showSentinelCeremony && !showSetup && !showProviderSetup}
            {vault.t(I18N_KEYS.LoginUnlockVault)}
          {:else if driveRecovery}
            {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
          {:else if showSetup}
            {(() => {
              const tArgs: Parameters<typeof vault.t>[0] = {
                key: I18N_KEYS.OnboardingConnectTo,
                replacements: { provider: setupProviderName },
              }
              return vault.t(tArgs)
            })()}
          {:else if addProviderOpen}
            {vault.t(I18N_KEYS.OnboardingAddProvider)}
          {:else if vault.keyringRecoveryActive}
            {vault.t(I18N_KEYS.FirstRunRestoreTitle)}
          {:else}
            {vault.t(I18N_KEYS.OnboardingSetupStorage)}
          {/if}
        </h2>
        {#if isUnlocking}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.LoginUnlocking)}
          </p>
        {:else if showSetup && setupType === 'github'}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingGithubDescription)}
          </p>
        {:else if showSetup && setupType === 'oauth-file'}
          {#if !driveRecovery}
            <p class="text-sm text-pretty text-muted-foreground">
              {vault.t(I18N_KEYS.AuthStorageSyncSetupDesc)}
            </p>
          {/if}
        {:else if showSetup && setupType === 's3'}
          <!-- The title names the task; the S3 form carries its one line. -->
        {:else if showSetup}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingLocalDescription)}
          </p>
        {:else if addProviderOpen}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.OnboardingAnotherProvider)}
          </p>
        {/if}
      </div>
    </header>
