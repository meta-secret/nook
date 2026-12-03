<script lang="ts">
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringRecoveryKind } from '$lib/vault/identity-join-wait'
  import { RemoteVaultChoices } from '$lib/vault/state/provider.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import SetupDockBack from './SetupDockBack.svelte'
  import { focusAfterRender } from './focus-after-render'

  let { vault, showSetup, localFolder, busy, onBack }: {
    vault: VaultState
    showSetup: boolean
    localFolder: boolean
    busy: boolean
    onBack: () => void
  } = $props()
  const listed = $derived(vault.remoteVaultChoices.identities.length > 0)

  function back(): void {
    if (showSetup && vault.keyringRecovery.kind === KeyringRecoveryKind.Words) {
      vault.keyringRecovery = { kind: KeyringRecoveryKind.None }
    } else if (showSetup && listed) {
      vault.remoteVaultChoices = RemoteVaultChoices.NONE
    } else {
      onBack()
      return
    }
    void focusAfterRender('backup-service-heading')
  }
</script>

<SetupDockBack
  label={vault.t(I18N_KEYS.FirstRunBack)}
  testId={!showSetup ? 'login-back-to-get-started' : localFolder && !listed ? 'login-local-folder-change-provider' : 'cancel-provider-setup'}
  disabled={showSetup && (busy || vault.identityControl.busy)}
  onBack={back}
/>
