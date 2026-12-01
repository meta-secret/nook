<script lang="ts">
  import {
    ArrowRightLeft,
    CircleQuestionMark,
    Cloud,
    KeyRound,
    LockKeyhole,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import './device-setup-layout.css'

  let {
    vault,
    receiving = false,
    fromInvite = false,
  }: { vault: VaultState; receiving?: boolean; fromInvite?: boolean } = $props()
  const explanationId = $props.id()
  let expanded = $state(false)
</script>

<figure
  class="device-setup-layout"
  class:receiving
  aria-label={vault.t(
    receiving
      ? fromInvite
        ? I18N_KEYS.ReceiverDiagram
        : I18N_KEYS.ReceiverNeutralDiagram
      : I18N_KEYS.FirstRunLocalFirstDiagramDescription,
  )}
>
  <figcaption>
    <div class="caption-header">
      {#if receiving}
        <h1 id="returning-user-heading" tabindex="-1">
          {vault.t(I18N_KEYS.FirstRunReturning)}
        </h1>
      {:else}
        <h1>{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
      {/if}
      <button
        class="help"
        type="button"
        aria-label={vault.t(I18N_KEYS.FirstRunHowItWorks)}
        title={vault.t(I18N_KEYS.FirstRunHowItWorks)}
        aria-expanded={expanded}
        aria-controls={explanationId}
        onclick={() => (expanded = !expanded)}
      >
        <CircleQuestionMark size={18} strokeWidth={1.6} aria-hidden="true" />
      </button>
    </div>
    <div class="explanation" id={explanationId} hidden={!expanded}>
      <p class="intro">{vault.t(I18N_KEYS.FirstRunGuideFaqIntro)}</p>
      <p class="principles">
        <span
          ><LockKeyhole size={17} aria-hidden="true" /><span
            >{vault.t(I18N_KEYS.FirstRunGuideFaqEncryption)}</span
          ></span
        >
        <span
          ><Cloud size={17} aria-hidden="true" /><span
            >{vault.t(I18N_KEYS.FirstRunGuideFaqStorage)}</span
          ></span
        >
        <span
          ><KeyRound size={17} aria-hidden="true" /><span
            >{vault.t(I18N_KEYS.FirstRunGuideFaqAccess)}</span
          ></span
        >
      </p>
    </div>
  </figcaption>
  <div class="locations">
    {#snippet connector()}
      <span class="connector" aria-hidden="true"
        ><ArrowRightLeft size={24} strokeWidth={2} /></span
      >
    {/snippet}
    <div class="location source">
      <span class="location-label">
        {vault.t(
          receiving
            ? fromInvite
              ? I18N_KEYS.ReceiverInviteSender
              : I18N_KEYS.ReceiverOtherDevice
            : I18N_KEYS.FirstRunGuideMyDevice,
        )}
      </span>
      <div class="symbol">
        <VaultPictogram
          kind={PictogramKind.Device}
          label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
        />
      </div>
    </div>
    {@render connector()}
    <div class="location cloud">
      <span class="location-label"
        >{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span
      >
      <div class="symbol"><VaultPictogram kind={PictogramKind.Cloud} /></div>
    </div>
    {@render connector()}
    <div class="location destination">
      <span class="location-label">
        {vault.t(
          receiving
            ? I18N_KEYS.FirstRunGuideMyDevice
            : I18N_KEYS.FirstRunGuideAnotherDevice,
        )}
      </span>
      <div class="symbol">
        {#if receiving}
          <VaultPictogram
            kind={PictogramKind.Device}
            label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
          />
        {:else}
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
        {/if}
      </div>
    </div>
  </div>
</figure>

<style>
  figure {
    width: min(100%, var(--setup-max-width));
    margin: 0 auto;
  }
  figcaption {
    width: fit-content;
    max-width: 100%;
    margin-inline: auto;
  }
  .receiving .caption-header {
    justify-content: center;
  }
  .receiving h1 {
    font-size: clamp(1.18rem, 3vw, 1.88rem);
    line-height: 1.18;
  }
  h1:focus-visible {
    outline: 1px solid var(--setup-rule);
    outline-offset: 3px;
  }
  .caption-header {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  h1 {
    text-wrap: balance;
    font-size: clamp(1.6rem, 4.1vw, 2.7rem);
    font-weight: 440;
    letter-spacing: -0.052em;
    line-height: 1.08;
  }
  .help {
    display: grid;
    flex: none;
    place-items: center;
    width: 44px;
    height: 44px;
    color: var(--setup-dim);
  }
  .help:hover,
  .help:focus-visible,
  .help[aria-expanded='true'] {
    color: var(--setup-ink);
  }
  .explanation {
    width: min(41ch, 100%);
    contain: inline-size;
    margin-top: 16px;
    color: var(--setup-quiet);
  }
  .intro {
    color: var(--setup-ink);
    font-size: 1.06rem;
    line-height: 1.45;
    text-wrap: pretty;
  }
  .principles {
    display: grid;
    gap: 9px;
    margin-top: 14px;
    padding-top: 14px;
    border-top: 1px solid var(--setup-rule);
    font-size: 0.875rem;
    line-height: 1.5;
  }
  .principles > span {
    display: grid;
    grid-template-columns: 18px 1fr;
    gap: 10px;
    align-items: baseline;
  }
  .principles :global(svg) {
    align-self: start;
    margin-top: 2px;
    color: var(--setup-dim);
  }

  .locations {
    --cloud-size: calc(17 * var(--dot-pitch));
    display: grid;
    grid-template-columns: var(--sender-columns);
    grid-template-rows: auto auto;
    row-gap: 10px;
    margin-top: clamp(18px, 2.5vw, 28px);
    padding-block: 6px clamp(20px, 3vw, 28px);
    background: radial-gradient(
      ellipse closest-side,
      var(--setup-shadow) 24%,
      transparent
    );
    text-align: center;
  }
  .receiving .locations {
    grid-template-columns:
      var(--device-width) minmax(0, 1fr) var(--cloud-size)
      minmax(0, 1fr) var(--destination-width);
  }
  .location {
    min-width: 0;
    display: grid;
    grid-row: 1 / span 2;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: subgrid;
  }
  .location-label {
    align-self: end;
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
    grid-row: 2;
    display: grid;
    place-items: center;
    color: var(--setup-signal);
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
  .receiving .destination {
    grid-column: 5;
  }
  .receiving .location-label {
    max-width: min(26vw, 9.5rem);
  }
  .receiving .source .location-label {
    justify-self: start;
    text-align: start;
  }
  .receiving .destination .location-label {
    justify-self: end;
    text-align: end;
  }
  .receiving .source .symbol,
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
    grid-row: 2;
    align-self: center;
    display: flex;
    align-items: center;
    /* Each sender connector spans two columns, between the facing icon edges. */
    margin-inline: calc(25% + var(--left-symbol) / 2 + 4px)
      calc(25% + var(--right-symbol) / 2 + 4px);
    gap: 2px;
    color: var(--setup-quiet);
  }
  .connector:nth-child(2) {
    --left-symbol: var(--device-width);
    --right-symbol: var(--cloud-size);
    grid-column: 1 / span 2;
  }
  .connector:nth-child(4) {
    --left-symbol: var(--cloud-size);
    --right-symbol: var(--destination-width);
    grid-column: 2 / span 2;
  }
  .receiving .connector {
    margin-inline: 3px;
  }
  .receiving .connector:nth-child(2) {
    grid-column: 2;
  }
  .receiving .connector:nth-child(4) {
    grid-column: 4;
  }
  .connector::before,
  .connector::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--setup-rule);
  }
  @media (max-width: 380px) {
    figure:not(.receiving) .connector :global(svg) {
      width: 14px;
    }
    .receiving .cloud .location-label {
      max-width: calc(var(--cloud-size) + 1rem);
    }
    .receiving .source .location-label {
      max-width: 32vw;
    }
  }
</style>
