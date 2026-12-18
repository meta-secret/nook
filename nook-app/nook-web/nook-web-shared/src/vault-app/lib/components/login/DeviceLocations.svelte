<script lang="ts">
  import { ArrowRightLeft, Check, ChevronDown, X } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import type { MouseEventHandler } from 'svelte/elements'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import CloudIllustration from './CloudIllustration.svelte'
  import SyncLock from './SyncLock.svelte'
  import { SyncLeg } from './sync-leg'
  import LocationDetails from './LocationDetails.svelte'
  import { SetupDiagramTarget, SetupDetail, type LocationTopic } from './setup-detail'
  import { SetupCloudBrand } from './setup-cloud-service'

  let {
    vault,
    target,
    welcome = false,
    staticDevices = false,
    receiving = false,
    compact = false,
    connected = false,
    detail = SetupDetail.Closed,
    onDetail,
  }: {
    vault: VaultState
    target?: SetupDiagramTarget
    welcome?: boolean
    staticDevices?: boolean
    receiving?: boolean
    compact?: boolean
    connected?: SetupCloudBrand | false
    detail?: SetupDetail
    onDetail?: (mode: SetupDetail) => void
  } = $props()

  const panelId = $props.id()
  const interactive = $derived(!receiving && !compact && !!onDetail)
  const cloudSwitch = new FormControlFocus<HTMLButtonElement>()
  let locations = $state<HTMLDivElement>()
  let offline = $state(false)
  const expanded = $derived(
    detail === SetupDetail.Device || detail === SetupDetail.Others,
  )
  type LocationClick = Parameters<MouseEventHandler<HTMLButtonElement>>[0]
  let trigger: HTMLButtonElement | false = false
  $effect.pre(() => {
    if (!staticDevices) return
    const active = document.activeElement
    if (
      active && active !== cloudSwitch.ref &&
      (locations?.contains(active) || document.getElementById(panelId)?.contains(active))
    ) cloudSwitch.focus()
    if (expanded) onDetail?.(SetupDetail.Closed)
    trigger = false
  })

  function closeDetails(): void {
    onDetail?.(SetupDetail.Closed)
    if (trigger) trigger.focus()
  }

  const labels = {
    [SetupCloudBrand.Drive]: I18N_KEYS.ProviderPickerGoogleDrive,
    [SetupCloudBrand.S3]: I18N_KEYS.FirstRunGuideS3Brand,
    [SetupCloudBrand.GitHub]: I18N_KEYS.ProviderPickerGithub,
    [SetupCloudBrand.ICloud]: I18N_KEYS.ProviderPickerIcloud,
  }
  const cloudCaption = $derived.by(() => {
    if (offline) return vault.t(I18N_KEYS.FirstRunGuideDetailOffline)
    switch (connected) {
      case false:
        return vault.t(I18N_KEYS.FirstRunGuideMyOwnCloud)
      case SetupCloudBrand.Drive:
      case SetupCloudBrand.GitHub:
      case SetupCloudBrand.ICloud:
      case SetupCloudBrand.S3: {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.FirstRunGuideCloudConnected,
          replacements: { cloud: vault.t(labels[connected]) },
        }
        return vault.t(request)
      }
    }
  })
  const cloudDescription = $derived(
    [
      cloudCaption,
      !offline && !connected && vault.t(I18N_KEYS.FirstRunGuideCloudExamples),
      vault.t(
        offline
          ? I18N_KEYS.FirstRunGuideDetailLocal
          : I18N_KEYS.FirstRunGuideDetailSync,
      ),
    ]
      .filter(Boolean)
      .join(' '),
  )
</script>

{#snippet location(topic: LocationTopic, caption: string, art: Snippet)}
  {#if interactive && !staticDevices}
    <Button
      variant="plain"
      class="location-trigger"
      aria-expanded={detail === topic}
      aria-controls={panelId}
      aria-label={caption}
      onclick={(event: LocationClick) => {
        trigger = event.currentTarget
        onDetail?.(detail === topic ? SetupDetail.Closed : topic)
      }}
    >
      <span class="symbol">{@render art()}</span>
      <span class="location-label">
        {caption}
        <ChevronDown aria-hidden="true" size={14} />
      </span>
    </Button>
  {:else}
    <span class="location-label">{caption}</span>
    <span class="symbol">{@render art()}</span>
  {/if}
{/snippet}

{#snippet device()}
  <VaultPictogram
    kind={PictogramKind.Device}
    label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
  />
{/snippet}
{#snippet others()}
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
{/snippet}

<div
  bind:this={locations}
  class="locations"
  class:welcome-locations={welcome}
  class:targeted={Boolean(target)}
  class:compact
  class:flush={(staticDevices || welcome) && !compact}
  class:cloud-switch={interactive}
  class:offline={interactive && offline}
  class:expanded
>
  {#snippet connector(leg: SyncLeg)}
    <span class="connector" aria-hidden="true">
      {#if compact}
        <ArrowRightLeft size={24} strokeWidth={2} />
      {:else if welcome && interactive && !offline}
        <SyncLock {leg} />
      {/if}
    </span>
  {/snippet}
  <div class="location source" {...target === SetupDiagramTarget.Device ? { 'aria-current': 'step' } : {}}>
    {@render location(
      SetupDetail.Device,
      vault.t(I18N_KEYS.FirstRunGuideMyDevice),
      device,
    )}
  </div>
  {@render connector(SyncLeg.ToCloud)}
  {#if interactive}
    <div class="location cloud" {...target === SetupDiagramTarget.Cloud ? { 'aria-current': 'step' } : {}}>
      <Button
        variant="plain"
        class="location-trigger"
        {@attach cloudSwitch.attach}
        role="switch"
        aria-label={vault.t(I18N_KEYS.FirstRunGuideDetailCloud)}
        aria-checked={!offline}
        aria-describedby={panelId + '-preview'}
        onclick={() => (offline = !offline)}
      >
        <span class="symbol"><CloudIllustration brand={connected} /></span>
        <span class="location-label switch-label"
          >{cloudCaption}<span class="toggle" aria-hidden="true">
            {#if offline}<X size={11} strokeWidth={3.5} />{:else}<Check
                size={11}
                strokeWidth={3.5}
              />{/if}
          </span></span
        >
      </Button>
      <span hidden id={panelId + '-preview'}>{cloudDescription}</span>
    </div>
  {:else}
    <div class="location cloud" {...target === SetupDiagramTarget.Cloud ? { 'aria-current': 'step' } : {}}>
      <span class="location-label"
        >{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span
      >
      <span class="symbol"><VaultPictogram kind={PictogramKind.Cloud} /></span>
    </div>
  {/if}
  {@render connector(SyncLeg.FromCloud)}
  <div class="location destination" {...target === SetupDiagramTarget.Others ? { 'aria-current': 'step' } : {}}>
    {@render location(
      SetupDetail.Others,
      vault.t(I18N_KEYS.FirstRunGuideAnotherDevice),
      others,
    )}
  </div>
</div>

{#if interactive && !staticDevices}
  <LocationDetails {vault} {detail} {panelId} onClose={closeDetails} />
{/if}

<style>
  .locations.expanded {
    padding-bottom: 14px;
  }
  .location :global(.location-trigger) {
    grid-row: 1 / span 2;
    display: grid;
    grid-template-rows: subgrid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    min-height: 44px;
    cursor: pointer;
    text-align: center;
  }
  .location :global(.location-trigger:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 3px;
  }
  :global(.location-trigger) .location-label {
    position: relative;
    box-sizing: border-box;
    padding-inline-end: 1rem;
  }
  .location-label.switch-label {
    padding-inline-end: 1.875rem;
  }
  .toggle {
    position: absolute;
    inset-inline-end: 0;
    top: 50%;
    translate: 0 -50%;
    display: flex;
    align-items: center;
    width: 26px;
    height: 15px;
    padding: 2px;
    border-radius: 1rem;
    background: var(--setup-canvas);
    box-shadow: inset 0 0 0 1px var(--setup-quiet);
  }
  .switch-label .toggle :global(svg) {
    inset-inline-end: 13px;
  }
  .offline .switch-label .toggle :global(svg) {
    inset-inline-end: 2px;
  }
  .toggle::after {
    content: '';
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: var(--setup-ink);
    translate: 11px 0;
  }
  .offline .toggle::after {
    translate: 0;
  }
  @media (prefers-reduced-motion: no-preference) {
    .toggle::after {
      transition: translate 180ms ease;
    }
  }
  .location-label :global(svg) {
    position: absolute;
    inset-inline-end: 0;
    top: 50%;
    translate: 0 -50%;
  }
  :global(.location-trigger[aria-expanded='true'])
    .location-label
    :global(svg) {
    rotate: 180deg;
  }
  :global(.location-trigger:is(:hover, :focus-visible, [aria-expanded='true']))
    .location-label {
    color: var(--setup-ink);
  }
  @media (prefers-reduced-motion: no-preference) {
    .location-label :global(svg) {
      transition: rotate 160ms ease;
    }
  }
  .locations:not(.compact) {
    container: diagram / inline-size;
  }
  @container diagram (width < 22rem) {
    .location .location-label {
      font-size: 0.8125rem;
      padding-inline-end: 0;
    }
    .location-label > :global(svg),
    .location-label > .toggle {
      position: relative;
      top: auto;
      translate: none;
      margin: 0.25rem auto 0;
    }
    .location-label > :global(svg) {
      display: block;
    }
  }
  /* The switch draws a wider cloud with its brand marks. */
  .locations.cloud-switch {
    --cloud-size: calc(24 * var(--dot-pitch));
  }
  .offline .destination .symbol {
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
    .destination .symbol {
      transition: opacity 280ms ease;
    }
  }
  .locations {
    --connector-inset: 14px;
    --cloud-size: calc(17 * var(--dot-pitch));
    --link-min: 2.5rem;
    display: grid;
    /* Mirrored tracks: both device columns share one size that always fits
       the wider device art, the cloud column is its art, and the two links
       share the rest. The cloud therefore sits on the centreline. */
    grid-template-columns:
      minmax(var(--destination-width), 2fr) minmax(var(--link-min), 1fr)
      var(--cloud-size) minmax(var(--link-min), 1fr)
      minmax(var(--destination-width), 2fr);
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
  .location {
    min-width: 0;
    display: grid;
    grid-row: 1 / span 2;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: subgrid;
  }
  .location-label {
    grid-row: 2;
    align-self: start;
    justify-self: center;
    width: fit-content;
    max-width: 100%;
    text-wrap: balance;
    overflow-wrap: break-word;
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
  .targeted .location {
    --node-ink: var(--muted-foreground);
  }
  .targeted .location[aria-current='step'] {
    --node-ink: var(--foreground);
  }
  .targeted .location-label {
    font-weight: 400;
  }
  .targeted .location[aria-current='step'] .location-label {
    font-weight: 600;
  }
  .targeted .location-label,
  .targeted .symbol,
  .targeted .additional,
  .targeted .continuation,
  .targeted .cloud :global(.art) {
    color: var(--node-ink);
  }
  /* The cloud caption may spread under the links, which only occupy the
     art row, but never closer than half a gap to the device captions. */
  .cloud {
    justify-items: center;
  }
  .cloud > .location-label,
  .cloud > :global(.location-trigger) {
    width: max-content;
    max-width: calc(var(--cloud-size) + 2 * var(--link-min) - 0.5rem);
  }
  /* Each device hugs its link, its art centred over its caption, so the
     gaps between art and ruler match on both sides. */
  .source {
    grid-column: 1;
    justify-self: end;
  }
  .cloud {
    grid-column: 3;
  }
  .destination {
    grid-column: 5;
    justify-self: start;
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
    position: relative;
    pointer-events: none;
    grid-row: 1;
    align-self: center;
    display: flex;
    align-items: center;
    gap: 2px;
    margin-inline: var(--connector-inset);
    color: var(--setup-quiet);
  }
  .connector:nth-child(2) {
    grid-column: 2;
  }
  .connector:nth-child(4) {
    grid-column: 4;
  }
  /* A flush diagram spans its content column edge to edge with the cloud
     on the panel's centreline. Each device sits centred over its caption
     between two auto tracks, so its block meets the column edge whichever
     of art or caption is wider. The cloud spans the row and centres itself;
     each link runs from its device's art to the cloud, so the links differ
     when the device blocks do. */
  .locations.flush {
    --caption-room: 6rem;
    --link-room: calc(
      var(--cloud-size) + 4 * var(--connector-inset) + 2 * var(--link-min)
    );
    grid-template-columns:
      auto calc(11 * var(--dot-pitch)) auto minmax(0, 1fr)
      auto var(--destination-width) auto;
  }
  /* Captions keep whole words: a device block never shrinks below its
     longest word, and it wraps before crowding the cloud's caption or
     shortening its link below the minimum. */
  .flush .source,
  .flush .destination {
    min-width: auto;
    justify-self: stretch;
    grid-template-columns: auto;
  }
  .flush .source {
    grid-column: 1 / 4;
    max-width: min(
      100cqw - var(--link-room) - 11 * var(--dot-pitch),
      50cqw - var(--caption-room) / 2
    );
  }
  .flush .destination {
    grid-column: 5 / 8;
    max-width: min(
      100cqw - var(--link-room) - var(--destination-width),
      50cqw - var(--caption-room) / 2
    );
  }
  .flush .cloud {
    grid-column: 1 / -1;
    justify-self: center;
  }
  .flush .cloud > .location-label,
  .flush .cloud > :global(.location-trigger) {
    max-width: var(--caption-room);
  }
  .flush .connector:nth-child(2) {
    grid-column: 3 / -1;
    margin-inline: var(--connector-inset)
      calc(50cqw + var(--cloud-size) / 2 + var(--connector-inset));
  }
  .flush .connector:nth-child(4) {
    grid-column: 1 / 6;
    margin-inline: calc(50cqw + var(--cloud-size) / 2 + var(--connector-inset))
      var(--connector-inset);
  }
  /* On desktop, give both device groups the same width. The tracks on
     either side of each drawing keep its centre on the group axis while
     the connectors still start and end at the actual artwork. */
  @media (width >= 40rem) {
    .welcome-locations.flush {
      --caption-room: 9rem;
      --group-width: max(28%, var(--destination-width));
      --source-gap: calc((var(--group-width) - var(--device-width)) / 2);
      --destination-gap: calc((var(--group-width) - var(--destination-width)) / 2);
      grid-template-columns:
        var(--source-gap) var(--device-width) var(--source-gap) 1fr
        var(--destination-gap) var(--destination-width) var(--destination-gap);
    }
  }
  .compact .connector::before,
  .compact .connector::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--setup-rule);
  }
  /* Paint one ruler per link so tick spacing never restarts at the midpoint. */
  .locations:not(.compact) .connector {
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
  .locations:not(.compact) .connector:nth-child(4) {
    opacity: clamp(0.35, calc(var(--column, 3) - 1), 1);
  }
  @media (width < 40rem) {
    .locations:not(.compact) {
      --connector-inset: clamp(3px, 2.5vw - 5px, 6px);
      --link-min: 1.25rem;
    }
    /* One step under the body size leaves room for longer captions, such
       as Russian, on one line beside each other. */
    .welcome-locations .location-label {
      padding-inline-end: 0;
      font-size: clamp(0.8125rem, 3.6vw - 1px, 0.9375rem);
    }
    .welcome-locations .location-label > :global(svg),
    .welcome-locations .location-label > .toggle {
      position: relative;
      top: auto;
      translate: none;
      margin: 0.25rem auto 0;
    }
    .welcome-locations .location-label > :global(svg) {
      display: block;
    }
  }
  @media (360px <= width < 400px) {
    /* Leave two full tick intervals and room for wider system fonts
       when the device captions share a narrow row with the cloud. */
    .locations.welcome-locations.flush {
      --connector-inset: 2px;
      --link-min: 1.125rem;
      --caption-room: 5.75rem;
    }

    .welcome-locations .location-label {
      letter-spacing: -0.01em;
    }
  }
  @media (max-width: 380px) {
    .locations .connector :global(svg) {
      width: 14px;
    }
  }
  .locations.compact {
    --dot-pitch: 2.2px;
    --connector-inset: 4px;
    --destination-width: calc(31 * var(--dot-pitch));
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
