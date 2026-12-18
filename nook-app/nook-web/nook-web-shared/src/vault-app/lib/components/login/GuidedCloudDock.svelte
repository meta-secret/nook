<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { RefreshCw } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { ProviderConnectionProgress } from '$lib/vault/provider-connection-progress'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'
  import { SetupCloudBrand, type SetupCloudOption } from './setup-cloud-service'

  let {
    vault,
    vaultName,
    service,
    busy,
    error,
    retryLabel,
    onRetry,
    children,
  }: {
    vault: VaultState
    vaultName: string
    service: SetupCloudOption
    busy: boolean
    error: string
    retryLabel?: string
    onRetry: () => void | Promise<void>
    children: Snippet
  } = $props()

  const progress = $derived(
    new ProviderConnectionProgress(vault.providerConnectionPhase),
  )
  const step = $derived(progress.steps[progress.current])
</script>

<div
  class="setup-dock-row"
  class:s3-editing={service.brand === SetupCloudBrand.S3 && !busy && !error}
  data-testid="setup-cloud-form"
>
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
      <Button
        variant="setup"
        {@attach focusHeadingOnEntry}
        onclick={onRetry}
        data-testid="guided-cloud-retry"
        >{retryLabel || vault.t(I18N_KEYS.FirstRunConnectRetry)}</Button
      >
    {/if}
    <!-- The S3 form keeps its editable fields while the attempted connection runs. -->
    <div hidden={busy || Boolean(error)}>{@render children()}</div>
  </div>
</div>

<style>
  .setup-dock-row.s3-editing,
  .setup-dock-row:has(:global(.guided-cloud-inventory)):not(
      :has(.status, .failure)
    ) {
    grid-template-columns: minmax(0, 1fr);
    row-gap: 0.75rem;
  }
  /* The Drive account card names the cloud once it is signed in. */
  .setup-dock-row:has(:global(.drive-account)):not(:has(.status, .failure))
    .cloud {
    display: none;
  }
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
    color: var(--foreground);
    width: 2.75rem;
    aspect-ratio: 1;
  }
  .setup-dock-row:has(:global(.guided-cloud-inventory)):not(
      :has(.status, .failure)
    )
    .mark {
    width: 1.75rem;
  }
  .setup-dock-row:has(:global(.guided-cloud-inventory)):not(
      :has(.status, .failure)
    )
    .cloud
    h2 {
    font-size: 1rem;
  }
  .setup-dock-row:has(:global(.guided-cloud-inventory)):not(
      :has(.status, .failure)
    )
    .cloud
    p {
    display: none;
  }
  @media (width < 40rem) {
    /* Keep the name and its field together, with only Submit at the bottom. */
    .setup-dock-row > .setup-dock-controls:last-child:has(:global(.vault-name-form)) {
      margin-top: 0;
      flex: 1 0 auto;
      grid-template-rows: 1fr;
    }
    .setup-dock-controls > div:not([hidden]):has(:global(.vault-name-form)) {
      display: flex;
      flex-direction: column;
    }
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
