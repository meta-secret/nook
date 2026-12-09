<script lang="ts">
  import type { Snippet } from 'svelte'
  import {
    CircleQuestionMark,
    Cloud,
    KeyRound,
    LockKeyhole,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceLocations from './DeviceLocations.svelte'
  import './device-setup-layout.css'

  let {
    leading,
    utilities,
    vault,
    receiving = false,
    fromInvite = false,
  }: {
    /** Step navigation that sits opposite the utilities in the title row. */
    leading?: Snippet
    utilities?: Snippet
    vault: VaultState
    receiving?: boolean
    fromInvite?: boolean
  } = $props()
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
  <figcaption class:has-utilities={!!utilities || !!leading}>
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
      {#if leading}<div class="heading-leading">{@render leading()}</div>{/if}
      {#if utilities}<div class="heading-utilities">{@render utilities()}</div>{/if}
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
  <DeviceLocations {vault} {receiving} />
</figure>

<style>
  figure {
    width: 100%;
    margin: 0 auto;
  }
  figcaption {
    width: fit-content;
    max-width: 100%;
    margin-inline: auto;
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
    justify-content: center;
    align-items: center;
    gap: 2px;
  }
  .caption-header::before {
    content: '';
    flex: 0 0 44px;
  }
  .has-utilities {
    width: 100%;
  }
  .has-utilities .caption-header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, max-content) minmax(90px, 1fr);
  }
  .has-utilities .help,
  .heading-utilities {
    grid-column: 3;
    grid-row: 1;
  }
  .heading-leading {
    grid-column: 1;
    grid-row: 1;
    justify-self: start;
    min-width: 0;
  }
  @media (width < 36rem) {
    .heading-leading {
      grid-column: 1 / -1;
      grid-row: 2;
      margin-top: 0.75rem;
    }
  }
  .heading-utilities {
    justify-self: end;
    --keyring-popover-max-width: calc(100vw - 2rem);
  }
  h1 {
    text-wrap: balance;
    text-align: center;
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

</style>
