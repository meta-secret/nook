<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { focusHeadingOnEntry } from './focus-after-render'
  import { untrack } from 'svelte'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import LoginVaultNameForm from './LoginVaultNameForm.svelte'
  import { VaultNameHint } from './login-vault-name-form'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'

  let { vault }: { vault: VaultState } = $props()
  let draftName = $state(
    untrack(() => vault.t(I18N_KEYS.FirstRunGuidePersonalVault)),
  )
</script>

<LocalSetupStage
  {vault}
  current={2}
  focusOnReturn="login-vault-name"
  pendingLabel={vault.t(I18N_KEYS.LoginCreatingVault)}
>
  <section
    class="setup-dock-row"
    aria-labelledby="name-vault-heading"
    data-testid="first-run-vault-step"
  >
    <div class="setup-dock-context">
      <h2 id="name-vault-heading" tabindex="-1" {@attach focusHeadingOnEntry}>
        {vault.t(I18N_KEYS.FirstRunGuideNameVault)}
      </h2>
      <p>{vault.t(I18N_KEYS.FirstRunGuideVaultNamePurpose)}</p>
    </div>
    <div class="setup-dock-controls">
      <LoginVaultNameForm
        onboarding
        {vault}
        isVerifying={vault.isVerifying}
        isInitializing={vault.isInitializing}
        initialName={draftName}
        onNameChange={(name: string) => {
          draftName = name
        }}
        submitLabel={vault.t(I18N_KEYS.FirstRunVaultCreate)}
        hint={VaultNameHint.Hidden}
        onCreate={(name: string) =>
          new FirstRunActions(vault).createFirstVault(name)}
      />
    </div>
  </section>
</LocalSetupStage>
