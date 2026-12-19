<!-- After protection: sync with a cloud, or keep the vault on this device.
Keeping it here creates the keyring and its first vault at once. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { AppWindow, ChevronRight, Cloud, LoaderCircle, TriangleAlert } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunStage } from '$lib/vault/state/ui.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import LocalSetupStage from './LocalSetupStage.svelte'
  import { LocalSetupStep } from './local-setup-step'
  import { focusHeadingOnEntry } from './focus-after-render'

  let { vault, resumeStorage, commitProtection, onBack }: {
    vault: VaultState
    resumeStorage?: () => void
    commitProtection?: () => Promise<boolean>
    onBack?: () => void
  } = $props()
  const busy = $derived(
    vault.isVerifying || vault.isInitializing || vault.isSaving,
  )
  let creating = $state(false)

  async function startCloud(): Promise<void> {
    if (busy || creating) return
    if (commitProtection && !(await commitProtection())) return
    vault.firstRun = FirstRunStage.Discover
  }

  async function keepOnDevice(): Promise<void> {
    if (busy || creating) return
    creating = true
    try {
      if (commitProtection && !(await commitProtection())) return
      resumeStorage?.()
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
  {...onBack ? { onBack } : {}}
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
    <div class="storage-choices grid w-full">
      <Button
        variant="setup"
        id="setup-start-cloud"
        data-testid="setup-start-cloud"
        aria-labelledby="setup-cloud-choice"
        aria-describedby="setup-cloud-recommended setup-cloud-benefit"
        disabled={busy || creating}
        onclick={startCloud}
      >
        <Cloud size={23} aria-hidden="true" />
        <span class="cloud-copy">
          <span class="cloud-title">
            <span id="setup-cloud-choice">
              {vault.t(I18N_KEYS.FirstRunGuideSyncWithCloud)}
            </span>
            <span
              class="recommendation"
              id="setup-cloud-recommended"
              data-testid="setup-cloud-recommended"
            >
              {vault.t(I18N_KEYS.FirstRunStorageRecommended)}
            </span>
          </span>
          <span id="setup-cloud-benefit" class="cloud-benefit">
            {vault.t(I18N_KEYS.FirstRunStorageCloudDescription)}
          </span>
        </span>
        <ChevronRight size={18} aria-hidden="true" />
      </Button>
      <span class="choice-divider" data-testid="setup-storage-or" aria-hidden="true">
        {vault.t(I18N_KEYS.FirstRunOr)}
      </span>
      <Button
        variant="plain"
        class="local-choice"
        id="setup-open-vault"
        data-testid="setup-open-vault"
        aria-labelledby="setup-local-choice"
        aria-describedby="setup-local-consequence setup-local-warning"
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
          <AppWindow size={22} aria-hidden="true" />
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
        <span class="local-warning" id="setup-local-warning" data-testid="setup-local-warning">
          <TriangleAlert size={18} aria-hidden="true" />
          <span>{vault.t(I18N_KEYS.FirstRunStorageWarning)}</span>
        </span>
      </Button>
    </div>
  </section>
</LocalSetupStage>

<style>
  .storage-choices :global(button) {
    align-items: center;
    width: 100%;
    border-radius: 4px;
    text-align: start;
  }
  .storage-choices :global(button.device-setup-primary) {
    display: flex;
    justify-content: center;
    gap: 0.8125rem;
    min-height: 5.875rem;
    padding: 0.875rem 1rem;
    font-size: 1rem;
    font-weight: 650;
    line-height: 1.4;
  }
  .storage-choices :global(button.device-setup-primary > svg) {
    width: 23px;
    height: 23px;
    stroke-width: 1.8;
  }
  .storage-choices :global(button.device-setup-primary > svg:last-child) {
    width: 18px;
    height: 18px;
  }
  .cloud-copy {
    display: grid;
    flex: 1;
    min-width: 0;
    gap: 0.375rem;
    overflow-wrap: anywhere;
  }
  .cloud-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.25rem 0.625rem;
  }
  .recommendation {
    padding: 0.1875rem 0.4375rem;
    border-radius: 4px;
    background: color-mix(in srgb, currentColor 10%, transparent);
    font-size: 0.6875rem;
    font-weight: 550;
  }
  .cloud-benefit {
    font-size: 0.875rem;
    font-weight: 400;
    opacity: 0.82;
  }
  .choice-divider {
    display: flex;
    align-items: center;
    justify-content: center;
    justify-self: center;
    gap: 0.875rem;
    width: 60%;
    height: 3rem;
    font-size: 0.875rem;
    font-weight: 400;
    line-height: 1.25rem;
    color: color-mix(in srgb, var(--setup-ink) 68%, transparent);
  }
  .choice-divider::before,
  .choice-divider::after {
    content: '';
    flex: 1;
    height: 1px;
    background: color-mix(in srgb, var(--setup-ink) 27%, transparent);
  }
  .storage-choices :global(.local-choice) {
    display: grid;
    gap: 0.75rem;
    grid-template-columns: 1.375rem minmax(0, 1fr);
    color: var(--setup-ink);
    background: transparent;
    border: 2px dotted color-mix(in srgb, var(--setup-ink) 54%, transparent);
    padding: calc(1rem - 2px);
  }
  .local-warning {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: 1.375rem minmax(0, 1fr);
    align-items: baseline;
    column-gap: 0.75rem;
    border-top: 1px solid var(--setup-rule);
    padding-top: 0.75rem;
    color: var(--warning);
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .local-warning :global(svg) {
    justify-self: center;
    align-self: start;
    margin-top: 1px;
  }
  .storage-choices :global(.local-choice:enabled:hover) {
    background: var(--setup-action);
  }
  .storage-choices :global(.local-choice:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 3px;
  }
  .storage-choices :global(button:disabled) {
    opacity: 0.65;
  }
  .choice-copy {
    display: grid;
    gap: 0.25rem;
    font-size: 1rem;
    font-weight: 650;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .consequence {
    color: color-mix(in srgb, currentColor 85%, transparent);
    font-size: 0.875rem;
    text-wrap: pretty;
    font-weight: 400;
    line-height: 1.4;
  }
</style>
