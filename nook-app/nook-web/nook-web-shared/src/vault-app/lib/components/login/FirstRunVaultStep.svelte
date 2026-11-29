<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import LoginVaultNameForm from './LoginVaultNameForm.svelte'
  import { VaultNameHint } from './login-vault-name-form'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'

  let { vault }: { vault: VaultState } = $props()
</script>

<DeviceSetupGuide {vault} step={1}>
  <div class="grid w-full gap-3" data-testid="first-run-vault-step">
    <h2 class="text-lg font-semibold">
      {vault.t(I18N_KEYS.FirstRunGuideNameVault)}
    </h2>
    <LoginVaultNameForm
      {vault}
      isVerifying={vault.isVerifying}
      isInitializing={vault.isInitializing}
      initialName={vault.t(I18N_KEYS.FirstRunGuidePersonalVault)}
      submitLabel={vault.t(I18N_KEYS.FirstRunVaultCreate)}
      hint={VaultNameHint.Hidden}
      onCreate={(name: string) =>
        new FirstRunActions(vault).createFirstVault(name)}
    />
  </div>
</DeviceSetupGuide>
