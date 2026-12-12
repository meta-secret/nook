<!--
Reset this browser's device identity when its passkey or PIN cannot be used,
or its protected key cannot be read. Local encrypted vaults stay; saved sync
connections go. Shown where unlocking happens: setup tucks it behind a quiet
question, other unlock surfaces show the reset panel directly.
-->
<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { CloudOff, RotateCcw, ShieldCheck, Smartphone } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { DeviceProtectionRecoveryActions } from '$lib/vault/device-protection.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { DeviceRecoveryKind } from './device-recovery'

  let {
    vault,
    kind,
    recoveryAppId,
    onboarding = false,
  }: {
    vault: VaultState
    kind: Exclude<DeviceRecoveryKind, DeviceRecoveryKind.None>
    /** The app key the reset expects to replace. */
    recoveryAppId: string
    onboarding?: boolean
  } = $props()

  const question = $derived(
    kind === DeviceRecoveryKind.Pin
      ? I18N_KEYS.DeviceProtectionPinRecoveryAction
      : I18N_KEYS.DeviceProtectionRecoveryAction,
  )
  /** Setup opens the panel on purpose, so that opening is the confirmation. */
  const disclosed = $derived(
    onboarding && kind !== DeviceRecoveryKind.Unavailable,
  )

  function recover(): void {
    if (!disclosed && !confirm(vault.t(I18N_KEYS.DeviceProtectionRecoveryConfirm)))
      return
    const recoveryRequest: Parameters<
      DeviceProtectionRecoveryActions['resetDeviceProtectionForRecovery']
    >[0] = { expectedAppId: recoveryAppId }
    void new DeviceProtectionRecoveryActions(
      vault,
    ).resetDeviceProtectionForRecovery(recoveryRequest)
  }
</script>

{#snippet panel()}
  <div class="recovery-panel">
    {#if kind === DeviceRecoveryKind.Unavailable}
      <p class="recovery-cause">
        {vault.t(I18N_KEYS.DeviceProtectionUnavailableRecoveryWarning)}
      </p>
    {:else if !disclosed}
      <p class="recovery-cause">{vault.t(question)}</p>
    {/if}
    <ul class="recovery-effects">
      <li data-effect="removes">
        <CloudOff size={15} aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionRecoveryRemoves)}
      </li>
      <li data-effect="keeps">
        <ShieldCheck size={15} aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionRecoveryKeeps)}
      </li>
      <li data-effect="rejoin">
        <Smartphone size={15} aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionRecoveryRejoin)}
      </li>
    </ul>
    <Button
      variant="plain"
      class="recovery-reset"
      disabled={vault.isVerifying}
      data-testid="device-protection-recovery-btn"
      onclick={recover}
    >
      <RotateCcw size={15} aria-hidden="true" />
      {vault.t(I18N_KEYS.DeviceProtectionUnavailableRecoveryAction)}
    </Button>
  </div>
{/snippet}

{#if disclosed}
  <details class="recovery" data-testid="device-recovery" data-kind={kind}>
    <summary class="device-setup-secondary recovery-trigger"
      >{vault.t(question)}</summary
    >
    {@render panel()}
  </details>
{:else}
  <div class="recovery" data-testid="device-recovery" data-kind={kind}>
    {@render panel()}
  </div>
{/if}

<style>
  .recovery {
    display: grid;
    min-width: 0;
  }
  .recovery-trigger {
    font-size: 0.8125rem;
  }
  details[open] > .recovery-panel {
    margin-top: 0.5rem;
  }
  .recovery-panel {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
    padding: 0.875rem 1rem;
    border-left: 2px solid
      color-mix(in oklab, var(--destructive) 70%, var(--border));
    border-radius: var(--radius);
    background: var(--card);
    text-align: start;
  }
  .recovery-cause {
    color: var(--foreground);
    font-size: 0.875rem;
    font-weight: 600;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
  .recovery-effects {
    display: grid;
    gap: 0.45rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.4;
  }
  .recovery-effects li {
    display: flex;
    align-items: flex-start;
    gap: 0.6rem;
    overflow-wrap: anywhere;
  }
  .recovery-effects :global(svg) {
    flex: none;
    margin-top: 0.1rem;
  }
  [data-effect='removes'] :global(svg) {
    color: var(--destructive);
  }
  [data-effect='keeps'] :global(svg) {
    color: var(--success);
  }
  .recovery-panel > :global(.recovery-reset) {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: 0.45rem;
    min-height: 2.5rem;
    padding-inline: 0.875rem;
    border: 1px solid color-mix(in oklab, var(--destructive) 60%, var(--border));
    border-radius: var(--radius);
    color: var(--destructive);
    font-size: 0.8125rem;
    font-weight: 500;
    transition: background-color 120ms;
  }
  .recovery-panel > :global(.recovery-reset:enabled:hover) {
    background: color-mix(in oklab, var(--destructive) 12%, transparent);
  }
  .recovery-panel > :global(.recovery-reset:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .recovery-panel > :global(.recovery-reset:disabled) {
    opacity: 0.55;
  }
</style>
