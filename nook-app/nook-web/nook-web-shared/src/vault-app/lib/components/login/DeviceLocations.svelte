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
  import LocationDetails from './LocationDetails.svelte'
  import { SetupDetail, type LocationTopic } from './setup-detail'
  import { SetupCloudBrand } from './setup-cloud-service'

  let {
    vault,
    welcome = false,
    staticDevices = false,
    receiving = false,
    compact = false,
    connected = false,
    detail = SetupDetail.Closed,
    onDetail,
  }: {
    vault: VaultState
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
  class:receiving
  class:compact
  class:offline={interactive && offline}
  class:expanded
>
  {#snippet connector()}
    <span class="connector" aria-hidden="true">
      {#if compact}
        <ArrowRightLeft size={24} strokeWidth={2} />
      {/if}
    </span>
  {/snippet}
  <div class="location source">
    {@render location(
      SetupDetail.Device,
      vault.t(I18N_KEYS.FirstRunGuideMyDevice),
      device,
    )}
  </div>
  {@render connector()}
  {#if interactive}
    <div class="location cloud">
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
    <div class="location cloud">
      <span class="location-label"
        >{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span
      >
      <span class="symbol"><VaultPictogram kind={PictogramKind.Cloud} /></span>
    </div>
  {/if}
  {#if !receiving}
    {@render connector()}
    <div class="location destination">
      {@render location(
        SetupDetail.Others,
        vault.t(I18N_KEYS.FirstRunGuideAnotherDevice),
        others,
      )}
    </div>
  {/if}
  {#if welcome && interactive && !offline}
    <SyncLock />
  {/if}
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
    color: light-dark(#11723d, #5fe39b);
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
  .offline .toggle {
    color: light-dark(#be2424, #ff8282);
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
  .locations:not(.receiving, .compact) {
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
  .location-label {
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
    pointer-events: none;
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
  .compact .connector::before,
  .compact .connector::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--setup-rule);
  }
  /* Paint one ruler per link so tick spacing never restarts at the midpoint. */
  .locations:not(.compact) .connector {
    --cloud-gap: calc(25% + var(--cloud-size) / 2 + var(--connector-inset));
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
  .locations:not(.compact):not(.receiving) .connector:nth-child(2) {
    margin-inline: calc(var(--device-width) + var(--connector-inset)) var(--cloud-gap);
  }
  .locations:not(.compact):not(.receiving) .connector:nth-child(4) {
    margin-inline: var(--cloud-gap) calc(var(--destination-width) + var(--connector-inset));
  }
  .locations.receiving .connector:nth-child(2) {
    margin-inline: 14px;
  }
  .locations:not(.compact) .connector:nth-child(4) {
    opacity: clamp(0.35, calc(var(--column, 3) - 1), 1);
  }
  @media (width < 40rem) {
    .welcome-locations {
      --connector-inset: clamp(3px, 5vw - 13px, 7px);
      /* The first device sits at 40% of its column, 20% of the two-column link. */
      --sync-source: calc(40% / 3 + var(--device-width) / 2);
    }
    .welcome-locations .source .symbol {
      justify-items: center;
      padding-inline-end: 20%;
    }
    .welcome-locations .location-label {
      justify-self: center;
      text-align: center;
      padding-inline-end: 0;
      font-size: clamp(0.8125rem, 3.6vw, 0.9375rem);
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
    .locations.welcome-locations:not(.compact) .connector:nth-child(2) {
      margin-inline-start: calc(20% + var(--device-width) / 2 + var(--connector-inset));
    }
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
