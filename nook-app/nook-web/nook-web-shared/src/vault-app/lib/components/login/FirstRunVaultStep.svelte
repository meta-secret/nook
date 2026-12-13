<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { focusHeadingOnEntry } from './focus-after-render'
  import { untrack } from 'svelte'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import DeviceSetupGuide from './DeviceSetupGuide.svelte'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { LocalSetupStep } from './local-setup-step'
  import SeparateKeyNotice from './SeparateKeyNotice.svelte'
  import { FirstRunKeyringStep } from '$lib/vault/first-run-keyring.svelte'
  import SeparatePasskeyPrompt from './SeparatePasskeyPrompt.svelte'
  import LoginVaultNameForm from './LoginVaultNameForm.svelte'
  import { VaultNameHint } from './login-vault-name-form'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'

  let {
    vault,
    draftName = $bindable(
      untrack(() => vault.t(I18N_KEYS.FirstRunGuidePersonalVault)),
    ),
  }: { vault: VaultState; draftName?: string } = $props()
  const firstRun = new FirstRunActions(untrack(() => vault))
  const localOnly = $derived(vault.firstRun === FirstRunStage.LocalVault)
</script>

{#snippet nameForm()}
  <section
    class="setup-dock-row"
    aria-labelledby="name-vault-heading"
    data-testid="first-run-vault-step"
  >
    <div class="setup-dock-context">
      <h2 id="name-vault-heading" tabindex="-1" {@attach focusHeadingOnEntry}>
        {vault.t(
          localOnly
            ? I18N_KEYS.FirstRunGuideCreateLocalVault
            : I18N_KEYS.FirstRunGuideNameVault,
        )}
      </h2>
      {#if !localOnly}<p>
          {vault.t(I18N_KEYS.FirstRunGuideVaultNamePurpose)}
        </p>{/if}
    </div>
    <div class="setup-dock-controls">
      {#if firstRun.keyring.step === FirstRunKeyringStep.CreatePasskey}
        <SeparatePasskeyPrompt
          {vault}
          keyring={firstRun.keyring}
          onReady={() => firstRun.createFirstVault(draftName)}
        />
      {:else}
        {#if localOnly}<SeparateKeyNotice {vault} />{/if}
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
          onCreate={(name: string) => firstRun.createFirstVault(name)}
        />
      {/if}
    </div>
  </section>
{/snippet}

{#if localOnly}
  <DeviceSetupGuide {vault} step={1}>
    {#snippet navigation()}
      <SetupDockBack
        label={vault.t(I18N_KEYS.CommonBack)}
        testId="setup-local-back"
        disabled={vault.isVerifying || vault.isInitializing || vault.isSaving}
        onBack={() => {
          vault.dismissError()
          switch (firstRun.keyring.step) {
            case FirstRunKeyringStep.CreatePasskey:
              firstRun.keyring.step = FirstRunKeyringStep.NameVault
              break
            case FirstRunKeyringStep.NameVault:
              vault.firstRun = FirstRunStage.Storage
              break
          }
        }}
      />
    {/snippet}
    {@render nameForm()}
  </DeviceSetupGuide>
{:else}
  <LocalSetupStage
    {vault}
    step={LocalSetupStep.Vault}
    focusOnReturn="login-vault-name"
    pendingLabel={vault.t(I18N_KEYS.LoginCreatingVault)}
  >
    {@render nameForm()}
  </LocalSetupStage>
{/if}
