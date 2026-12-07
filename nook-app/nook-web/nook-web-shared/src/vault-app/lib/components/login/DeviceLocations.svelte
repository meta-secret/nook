<script lang="ts">
  import { configured_vault_application_supports_extension } from '$app-wasm'
  import { ArrowRightLeft } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'

  const supportsExtension = configured_vault_application_supports_extension()

  let {
    vault,
    receiving = false,
    compact = false,
  }: { vault: VaultState; receiving?: boolean; compact?: boolean } = $props()
</script>

<div class="locations" class:receiving class:compact>
  <div class="location">
    <VaultPictogram kind={PictogramKind.Device} label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)} />
    <span>{vault.t(I18N_KEYS.FirstRunGuideMyDevice)}</span>
  </div>
  <ArrowRightLeft class="direction" aria-hidden="true" />
  <div class="location">
    <VaultPictogram kind={PictogramKind.Cloud} />
    <span>{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span>
    {#if !receiving && !compact}<small>{vault.t(I18N_KEYS.FirstRunLocalFirstOptionalSync)}</small>{/if}
  </div>
  {#if !receiving}
    <ArrowRightLeft class="direction" aria-hidden="true" />
    <div class="location">
      <VaultPictogram kind={PictogramKind.ApprovedDevices} extension={supportsExtension} label={vault.t(I18N_KEYS.FirstRunGuideDeviceSeries)} />
      <span>{vault.t(I18N_KEYS.FirstRunGuideAnotherDevice)}</span>
      {#if !compact && supportsExtension}<small>{vault.t(I18N_KEYS.ExtensionConsentDiagramExtension)}</small>{/if}
    </div>
  {/if}
</div>

<style>
  .locations {
    --pictogram-width: clamp(4.8rem, 13vw, 8.75rem);
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: start;
    gap: clamp(0.15rem, 1vw, 0.75rem);
    width: 100%;
    margin: clamp(1.25rem, 3vw, 2.25rem) auto;
  }
  .locations.receiving {
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    max-width: 29rem;
  }
  .location {
    display: grid;
    justify-items: center;
    gap: 0.2rem;
    color: var(--foreground);
    font-size: 0.875rem;
    font-weight: 550;
    line-height: 1.35;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .location small {
    color: var(--muted-foreground);
    font-size: 0.75rem;
    font-weight: 400;
  }
  .locations :global(.direction) {
    align-self: start;
    width: clamp(0.75rem, 2.4vw, 1.2rem);
    margin-top: calc(var(--pictogram-width) * 0.3);
    color: var(--dim);
  }
  .locations.compact {
    --pictogram-width: clamp(3.25rem, 6vw, 4.5rem);
    gap: 0.2rem;
    margin: 0;
  }
  .compact .location { font-size: 0.75rem; }
  .compact :global(.direction) { width: 0.75rem; }
  @media (width < 25rem) {
    .location { font-size: 0.8125rem; }
  }
</style>
