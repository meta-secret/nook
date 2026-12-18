<!-- After protection: sync with a cloud, or keep the vault on this device.
Keeping it here creates the keyring and its first vault at once. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { ChevronRight, Cloud, LoaderCircle, Smartphone } from '@lucide/svelte'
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
    class="w-full text-start"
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
    </div>
    <div class="grid w-full gap-3 pt-5">
      <Button
        variant="choice-path"
        id="setup-start-cloud"
        data-testid="setup-start-cloud"
        aria-labelledby="setup-cloud-choice"
        aria-describedby="setup-cloud-benefit"
        disabled={busy || creating}
        onclick={() => (vault.firstRun = FirstRunStage.Discover)}
      >
        <Cloud size={20} aria-hidden="true" />
        <span class="choice-copy">
          <span id="setup-cloud-choice"
            >{vault.t(I18N_KEYS.FirstRunGuideSyncWithCloud)}</span
          >
          <span id="setup-cloud-benefit" class="consequence">
            {vault.t(I18N_KEYS.FirstRunStorageCloudDescription)}
          </span>
        </span>
        <ChevronRight size={16} aria-hidden="true" />
      </Button>
      <Button
        variant="choice-path"
        id="setup-open-vault"
        data-testid="setup-open-vault"
        aria-labelledby="setup-local-choice"
        aria-describedby="setup-local-consequence"
        aria-busy={creating}
        disabled={busy || creating}
        onclick={() => void keepOnDevice()}
      >
        {#if creating}
          <LoaderCircle
            class="size-5 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />
        {:else}
          <Smartphone size={20} aria-hidden="true" />
        {/if}
        <span class="choice-copy">
          <span id="setup-local-choice">
            {vault.t(
              creating
                ? I18N_KEYS.LoginCreatingVault
                : I18N_KEYS.FirstRunGuideUseLocal,
            )}
          </span>
          <span id="setup-local-consequence" class="consequence">
            {vault.t(I18N_KEYS.FirstRunStorageLocalDescription)}
          </span>
        </span>
        <ChevronRight size={16} aria-hidden="true" />
      </Button>
    </div>
  </section>
</LocalSetupStage>

<style>
  .choice-copy {
    display: grid;
    gap: 0.25rem;
    font-size: 1rem;
    font-weight: 650;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .consequence {
    color: var(--setup-quiet);
    font-size: 0.9375rem;
    font-weight: 400;
    line-height: 1.4;
  }
</style>
