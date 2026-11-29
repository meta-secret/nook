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

  let { vault, receiving = false }: { vault: VaultState; receiving?: boolean } =
    $props()
  const explanationId = $props.id()
  let expanded = $state(false)
</script>

<figure
  class="device-setup-layout"
  class:receiving
  aria-label={vault.t(
    receiving
      ? I18N_KEYS.ReceiverDiagram
      : I18N_KEYS.FirstRunLocalFirstDiagramDescription,
  )}
>
  <figcaption>
    <div class="caption-header">
      <h1>{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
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
    {#snippet device(
      label: string,
      kind: PictogramKind.Laptop | PictogramKind.Phone,
    )}
      <div class="location">
        <span class="location-label">{label}</span>
        <div class="symbol">
          <VaultPictogram
            {kind}
            label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
          />
        </div>
      </div>
    {/snippet}
    {@render device(
      vault.t(I18N_KEYS.FirstRunGuideMyDevice),
      receiving ? PictogramKind.Phone : PictogramKind.Laptop,
    )}
    {#if receiving}
      <span class="receiver-sync" aria-hidden="true"
        ><ArrowRightLeft size={24} strokeWidth={2} /></span
      >
    {/if}
    <div class="location" class:receiver-cloud={receiving}>
      <span class="location-label"
        >{vault.t(I18N_KEYS.FirstRunGuideMyCloud)}</span
      >
      <div class="symbol">
        {#if !receiving}{@render connector()}{/if}
        <VaultPictogram kind={PictogramKind.Cloud} />
        {#if !receiving}{@render connector()}{/if}
      </div>
    </div>
    {#if !receiving}{@render device(
        vault.t(I18N_KEYS.FirstRunGuideAnotherDevice),
        PictogramKind.Phone,
      )}{/if}
  </div>
</figure>

<style>
  figure {
    width: min(100%, 44rem);
    margin: 0 auto;
  }
  figcaption {
    width: fit-content;
    max-width: 100%;
    margin-inline: auto;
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
    grid-template-columns: var(--setup-columns);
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
  .location {
    min-width: 0;
    display: grid;
    grid-row: span 2;
    grid-template-rows: subgrid;
  }
  .location-label {
    display: flex;
    justify-content: center;
    align-items: center;
    align-self: end;
    gap: 5px;
    padding-inline: 2px;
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
  .connector {
    position: absolute;
    left: calc(3px - var(--laptop-inset));
    right: calc(50% + var(--cloud-size) / 2 + 4px);
    display: flex;
    align-items: center;
    gap: 2px;
    color: var(--setup-quiet);
  }
  .connector:last-child {
    left: calc(50% + var(--cloud-size) / 2 + 4px);
    right: calc(3px - var(--phone-inset));
  }
  .receiver-cloud {
    grid-area: 1 / 3 / span 2;
  }
  .receiver-sync {
    grid-area: 2 / 2;
    display: flex;
    align-items: center;
    gap: 2px;
    color: var(--setup-quiet);
    margin-inline: calc(4px - var(--first-inset)) calc(4px - var(--last-inset));
  }
  .receiver-sync::before,
  .receiver-sync::after,
  .connector::before,
  .connector::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--setup-rule);
  }
</style>
