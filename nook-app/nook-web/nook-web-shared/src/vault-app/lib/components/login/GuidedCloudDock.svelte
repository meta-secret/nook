<script lang="ts">
  import { RefreshCw } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { ProviderConnectionProgress } from '$lib/vault/provider-connection-progress'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'
  import type { SetupCloudOption } from './setup-cloud-service'

  let {
    vault,
    vaultName,
    service,
    busy,
    backDisabled = false,
    error,
    retryLabel,
    onBack,
    onRetry,
    children,
  }: {
    vault: VaultState
    vaultName: string
    service: SetupCloudOption
    busy: boolean
    backDisabled?: boolean
    error: string
    retryLabel?: string
    onBack: () => void
    onRetry: () => void | Promise<void>
    children: Snippet
  } = $props()

  const progress = $derived(
    new ProviderConnectionProgress(vault.providerConnectionPhase),
  )
  const step = $derived(progress.steps[progress.current])
</script>

<div class="setup-dock-row" data-testid="setup-cloud-form">
  <SetupDockBack
    label={vault.t(I18N_KEYS.FirstRunGuideBackToCloud)}
    disabled={busy || backDisabled}
    {onBack}
    testId="identity-page-back"
  />
  <div class="setup-dock-context cloud" data-testid="guided-cloud-provider">
    <span class="mark"><SetupCloudMark brand={service.brand} /></span>
    <div>
      <h2 id="setup-cloud-title" tabindex="-1">{vault.t(service.label)}</h2>
      <p>{vaultName}</p>
    </div>
  </div>
  <div class="setup-dock-controls">
    {#if busy}
      <p
        class="status"
        role="status"
        aria-atomic="true"
        data-testid="guided-cloud-status"
        data-phase={vault.providerConnectionPhase}
      >
        <RefreshCw
          class="size-4 shrink-0 animate-spin motion-reduce:animate-none"
          aria-hidden="true"
        />
        {vault.t(step?.titleKey || I18N_KEYS.CommonConnecting)}
      </p>
    {:else if error}
      <p role="alert" class="failure" data-testid="guided-cloud-error">
        {error}
      </p>
      <button
        type="button"
        class="device-setup-primary"
        {@attach focusHeadingOnEntry}
        onclick={onRetry}
        data-testid="guided-cloud-retry"
        >{retryLabel || vault.t(I18N_KEYS.FirstRunConnectRetry)}</button
      >
    {/if}
    <!-- The S3 form keeps its editable fields while the attempted connection runs. -->
    <div hidden={busy || Boolean(error)}>{@render children()}</div>
  </div>
</div>

<style>
  .cloud {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: 0.75rem;
  }
  .mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 2.75rem;
    aspect-ratio: 1;
  }
  .cloud p {
    overflow-wrap: anywhere;
  }
  .status {
    display: flex;
    min-height: 44px;
    align-items: center;
    gap: 0.65rem;
    color: var(--setup-ink);
    font-size: 0.93rem;
    line-height: 1.4;
  }
  .failure {
    color: var(--destructive);
    overflow-wrap: anywhere;
    font-size: 0.875rem;
    line-height: 1.45;
  }
</style>
