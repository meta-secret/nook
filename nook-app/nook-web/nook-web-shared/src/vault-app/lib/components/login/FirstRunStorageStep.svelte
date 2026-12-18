<!-- After protection: sync with a cloud, or keep the vault on this device.
Keeping it here creates the keyring and its first vault at once. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Cloud, LoaderCircle, Smartphone } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { LocalSetupStep } from './local-setup-step'
  import { focusHeadingOnEntry } from './focus-after-render'

  let { vault }: { vault: VaultState } = $props()
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )
  let creating = $state(false)

  async function keepOnDevice(): Promise<void> {
    if (busy || creating) return
    creating = true
    try {
      await new FirstRunActions(vault).createLocalVault()
    } finally {
      creating = false
    }
  }
</script>

<LocalSetupStage
  {vault}
  step={LocalSetupStep.Storage}
  focusOnReturn="setup-start-cloud"
>
  <section
    class="sync-decision w-full text-start"
    aria-labelledby="choose-storage-heading"
    data-testid="first-run-storage-step"
  >
    <div class="setup-shell-head">
      <h2
        id="choose-storage-heading"
        class="setup-heading"
        tabindex="-1"
        {@attach focusHeadingOnEntry}
      >
        {vault.t(I18N_KEYS.FirstRunStorageTitle)}
      </h2>
      <p id="setup-cloud-benefit" class="setup-summary">
        {vault.t(I18N_KEYS.FirstRunGuideDiscoverBenefit)}
      </p>
    </div>
    <div class="sync-actions grid w-full gap-2 pt-6">
      <Button
        variant="setup"
        id="setup-start-cloud"
        data-testid="setup-start-cloud"
        class="setup-primary-lead flex w-full items-center justify-center gap-2.5"
        aria-describedby="setup-cloud-benefit"
        disabled={busy || creating}
        onclick={() => (vault.firstRun = FirstRunStage.Discover)}
      >
        <Cloud size={20} aria-hidden="true" />
        {vault.t(I18N_KEYS.FirstRunGuideSyncWithCloud)}
      </Button>
      <Button
        variant="setup-secondary"
        id="setup-open-vault"
        data-testid="setup-open-vault"
        class="setup-alternative"
        aria-busy={creating}
        disabled={busy || creating}
        onclick={() => void keepOnDevice()}
      >
        {#if creating}
          <LoaderCircle class="size-4 animate-spin" aria-hidden="true" />
          {vault.t(I18N_KEYS.LoginCreatingVault)}
        {:else}
          <Smartphone size={18} aria-hidden="true" />
          {vault.t(I18N_KEYS.FirstRunGuideUseLocal)}
        {/if}
      </Button>
    </div>
  </section>
</LocalSetupStage>

<style>
  @media (width < 40rem) {
    .sync-decision {
      display: flex;
      flex: 1 0 auto;
      flex-direction: column;
    }
    .sync-actions {
      margin-top: auto;
    }
  }
</style>
