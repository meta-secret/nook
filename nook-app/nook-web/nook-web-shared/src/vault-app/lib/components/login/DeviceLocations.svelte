<script lang="ts">
  import { ArrowRightLeft } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import CloudIllustration from './CloudIllustration.svelte'
  import { CloudPreview } from './cloud-preview'
  import { SetupCloudBrand } from './setup-cloud-service'
  import { ChoiceChips, type ChoiceChip } from '$lib/components/ui/choice-chips'

  let {
    vault,
    receiving = false,
    compact = false,
    connected = false,
    preview = CloudPreview.Closed,
    onPreview,
  }: {
    vault: VaultState
    receiving?: boolean
    compact?: boolean
    connected?: SetupCloudBrand | false
    preview?: CloudPreview
    onPreview?: (mode: CloudPreview) => void
  } = $props()

  const panelId = $props.id()
  const offline = $derived(
    preview === CloudPreview.Offline || preview === CloudPreview.HelpOffline,
  )
  const expanded = $derived(
    preview === CloudPreview.Drive ||
      preview === CloudPreview.S3 ||
      preview === CloudPreview.Offline,
  )
  const brand: SetupCloudBrand | false = $derived.by(() => {
    switch (preview) {
      case CloudPreview.Drive:
        return SetupCloudBrand.Drive
      case CloudPreview.S3:
        return SetupCloudBrand.S3
      case CloudPreview.Offline:
        return false
      case CloudPreview.Closed:
      case CloudPreview.Help:
      case CloudPreview.HelpOffline:
        return connected
    }
  })
  const choices: ChoiceChip<CloudPreview>[] = $derived([
    {
      value: CloudPreview.Drive,
      label: vault.t(I18N_KEYS.ProviderPickerGoogleDrive),
    },
    { value: CloudPreview.S3, label: vault.t(I18N_KEYS.FirstRunGuideS3Brand) },
    {
      value: CloudPreview.Offline,
      label: vault.t(I18N_KEYS.FirstRunGuideCloudOffline),
    },
  ])

  function togglePreview(): void {
    switch (preview) {
      case CloudPreview.Drive:
      case CloudPreview.S3:
      case CloudPreview.Offline:
        onPreview?.(CloudPreview.Closed)
        break
      case CloudPreview.Closed:
      case CloudPreview.Help:
      case CloudPreview.HelpOffline:
        onPreview?.(CloudPreview.Drive)
        break
    }
  }
</script>

<div
  class="locations"
  class:receiving
  class:compact
  class:offline
  class:expanded
>
  {#snippet connector()}
    <span class="connector" aria-hidden="true"
      >{#if compact}<ArrowRightLeft size={24} strokeWidth={2} />{/if}</span
    >
  {/snippet}
  <div class="location source">
    <span class="location-label">
      {vault.t(I18N_KEYS.FirstRunGuideMyDevice)}
    </span>
    <div class="symbol">
      <VaultPictogram
        kind={PictogramKind.Device}
        label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
      />
    </div>
  </div>
  {@render connector()}
  {#if receiving || compact || !onPreview}
    <div class="location cloud">
      <span class="location-label"
        >{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span
      >
      <div class="symbol"><VaultPictogram kind={PictogramKind.Cloud} /></div>
    </div>
  {:else}
    <CloudIllustration
      {vault}
      {brand}
      {expanded}
      controls={panelId}
      toggle={togglePreview}
    />
  {/if}
  {#if !receiving}
    {@render connector()}
    <div class="location destination">
      <span class="location-label">
        {vault.t(I18N_KEYS.FirstRunGuideAnotherDevice)}
      </span>
      <div class="symbol">
        <span
          class="device-series"
          role="img"
          aria-label={vault.t(I18N_KEYS.FirstRunGuideDeviceSeries)}
        >
          <VaultPictogram kind={PictogramKind.Device} />
          <svg
            class="continuation"
            viewBox="0 0 15 3"
            fill="currentColor"
            aria-hidden="true"
          >
            <circle cx="1.5" cy="1.5" r="1.3" />
            <circle cx="7.5" cy="1.5" r="1.3" />
            <circle cx="13.5" cy="1.5" r="1.3" />
          </svg>
          <span class="additional"
            ><VaultPictogram kind={PictogramKind.Device} /></span
          >
        </span>
      </div>
    </div>
  {/if}
</div>

{#if !receiving && !compact && onPreview}
  <div id={panelId} hidden={!expanded} class="preview">
    {#if expanded}
      <ChoiceChips
        label={vault.t(I18N_KEYS.FirstRunGuideCloudPreview)}
        {choices}
        value={preview}
        disabled={false}
        testid="cloud-preview"
        onpick={onPreview}
      />
      <p role="status">
        <span class="cue"
          >{vault.t(I18N_KEYS.FirstRunGuideCloudPreviewCue)} ·</span
        >
        {#if preview === CloudPreview.Drive}
          {vault.t(I18N_KEYS.FirstRunGuideCloudPreviewDrive)}
        {:else if preview === CloudPreview.S3}
          {vault.t(I18N_KEYS.FirstRunGuideCloudPreviewS3)}
        {:else if preview === CloudPreview.Offline}
          {vault.t(I18N_KEYS.FirstRunGuideCloudPreviewOffline)}
        {/if}
      </p>
    {/if}
  </div>
{/if}

<style>
  .locations.expanded {
    padding-bottom: 4px;
  }
  .preview::before {
    content: '';
    height: 14px;
    border-inline-start: 2px dotted var(--setup-dim);
  }
  .preview:not([hidden]) {
    display: grid;
    gap: 6px;
    justify-items: center;
    margin-bottom: 1.25rem;
    color: var(--setup-quiet);
    text-align: center;
    text-wrap: balance;
    font-size: 0.875rem;
  }
  .preview p {
    margin-top: 4px;
    line-height: 1.4;
  }
  .cue {
    color: var(--setup-quiet);
    font-size: 0.75rem;
    white-space: nowrap;
  }
  @media (max-width: 36rem) {
    .preview p {
      min-height: 2lh;
    }
  }
  .preview :global([role='radiogroup']) {
    justify-content: center;
  }
  .preview :global(button) {
    min-height: 44px;
  }
  .locations:not(.receiving, .compact) {
    --cloud-size: calc(24 * var(--dot-pitch));
  }
  .offline .destination {
    opacity: 0.32;
  }
  .connector {
    transform-origin: left;
  }
  .connector:nth-child(4) {
    transform-origin: right;
  }
  .offline .connector {
    transform: scaleX(0);
  }
  @media (prefers-reduced-motion: no-preference) {
    .connector {
      transition: transform 320ms ease;
    }
    .destination {
      transition: opacity 280ms ease;
    }
  }
  .locations {
    --cloud-size: calc(17 * var(--dot-pitch));
    display: grid;
    grid-template-columns: var(--sender-columns);
    grid-template-rows: auto auto;
    row-gap: 10px;
    margin-top: clamp(18px, 2.5vw, 28px);
    padding-block: 6px clamp(16px, 2.4vw, 24px);
    text-align: center;
  }
  :global(.dark) .locations:not(.compact) {
    background: radial-gradient(
      ellipse closest-side,
      var(--recess) 24%,
      transparent
    );
  }
  .locations.receiving {
    grid-template-columns: var(--receiver-columns);
  }
  .location {
    min-width: 0;
    display: grid;
    grid-row: 1 / span 2;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: subgrid;
  }
  .location-label,
  .locations :global(.cloud-trigger > .location-label) {
    grid-row: 2;
    align-self: start;
    justify-self: center;
    width: max-content;
    max-width: calc(100% - 0.25rem);
    text-wrap: balance;
    overflow-wrap: anywhere;
    color: var(--setup-quiet);
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.25;
  }
  .symbol {
    position: relative;
    grid-row: 1;
    display: grid;
    place-items: center;
    color: light-dark(var(--foreground), var(--primary));
  }
  .source {
    grid-column: 1;
  }
  .cloud {
    grid-column: 2;
  }
  .destination,
  .receiving .cloud {
    grid-column: 3;
  }
  .receiving .cloud .location-label {
    justify-self: end;
    text-align: end;
  }
  .receiving .location-label {
    max-width: min(26vw, 9.5rem);
  }
  .source .location-label {
    justify-self: start;
    text-align: start;
  }
  .destination .location-label {
    justify-self: end;
    text-align: end;
  }
  .source .symbol {
    justify-items: start;
  }
  .destination .symbol {
    justify-items: end;
  }
  .receiving .source .symbol {
    justify-items: center;
  }
  .additional {
    color: var(--setup-dim);
  }
  .device-series {
    display: flex;
    width: var(--destination-width);
    align-items: center;
    justify-content: space-between;
  }
  .continuation {
    width: calc(5 * var(--dot-pitch));
    color: var(--setup-quiet);
  }
  .additional {
    display: flex;
  }
  .connector {
    grid-row: 1;
    align-self: center;
    display: flex;
    align-items: center;
    --cloud-gap: calc(25% + var(--cloud-size) / 2 + 4px);
    gap: 2px;
    color: var(--setup-quiet);
  }
  .connector:nth-child(2) {
    margin-inline: calc(var(--device-width) + 4px) var(--cloud-gap);
    grid-column: 1 / span 2;
  }
  .connector:nth-child(4) {
    margin-inline: var(--cloud-gap) calc(var(--destination-width) + 4px);
    grid-column: 2 / span 2;
  }
  .receiving .connector:nth-child(2) {
    grid-column: 2;
    margin-inline: 4px;
  }
  .connector::before,
  .connector::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--setup-rule);
  }
  /* Progress ruler: the journey runs along the architecture's own links. */
  .locations:not(.compact) .connector::before,
  .locations:not(.compact) .connector::after {
    --tick-spacing: 8px;
    height: 14px;
    background:
      repeating-linear-gradient(
          90deg,
          var(--setup-ink) 0 1px,
          transparent 1px calc(6 * var(--tick-spacing))
        )
        center / 100% 14px no-repeat,
      repeating-linear-gradient(
          90deg,
          var(--setup-signal) 0 1px,
          transparent 1px var(--tick-spacing)
        )
        center / 100% 7px no-repeat;
  }
  .locations:not(.compact) .connector {
    gap: 0;
    --cloud-gap: calc(25% + var(--cloud-size) / 2 + 14px);
  }
  .locations:not(.compact):not(.receiving) .connector:nth-child(2) {
    margin-inline: calc(var(--device-width) + 14px) var(--cloud-gap);
  }
  .locations:not(.compact):not(.receiving) .connector:nth-child(4) {
    margin-inline: var(--cloud-gap) calc(var(--destination-width) + 14px);
  }
  .locations.receiving .connector:nth-child(2) {
    margin-inline: 14px;
  }
  .locations:not(.compact) .connector:nth-child(4) {
    opacity: clamp(0.35, calc(var(--column, 3) - 1), 1);
  }
  @media (max-width: 380px) {
    .locations:not(.receiving) .connector :global(svg) {
      width: 14px;
    }
  }
  .locations.compact {
    --dot-pitch: 2.2px;
    --device-width: calc(11 * var(--dot-pitch));
    --destination-width: calc(31 * var(--dot-pitch));
    --sender-columns: repeat(3, minmax(0, 1fr));
    --setup-quiet: var(--muted-foreground);
    --setup-dim: var(--dim);
    --setup-rule: var(--border);
    margin: 0;
    padding: 0;
    row-gap: 6px;
  }
  .compact .location-label {
    font-size: 0.75rem;
  }
  .compact .connector :global(svg) {
    width: 16px;
  }
  @media (width < 44rem) {
    .locations.compact {
      --dot-pitch: 1.8px;
      row-gap: 4px;
    }
    .compact .location-label {
      font-size: 0.6875rem;
    }
  }
</style>
