<script lang="ts">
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
    vault,
    receiving = false,
    fromInvite = false,
  }: { vault: VaultState; receiving?: boolean; fromInvite?: boolean } = $props()
  const explanationId = $props.id()
  let expanded = $state(false)
  const caption = $derived(vault.t(
    receiving
      ? fromInvite
        ? I18N_KEYS.ReceiverDiagram
        : I18N_KEYS.ReceiverNeutralDiagram
      : I18N_KEYS.FirstRunLocalFirstDiagramDescription,
  ))
</script>

<figure
  class="device-setup-layout"
  class:receiving
  aria-label={caption}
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
    <p class="caption">{caption}</p>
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
    width: 100%;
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
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
  }

  h1 {
    text-wrap: balance;
    text-align: start;
    font-size: clamp(1.6rem, 3vw, 2.125rem);
    font-weight: 600;
    letter-spacing: -0.035em;
    line-height: 1.08;
  }
  .caption {
    max-width: 60ch;
    margin-top: 0.375rem;
    color: var(--setup-quiet);
    font-size: 0.9375rem;
    line-height: 1.5;
  }
  .help {
    display: grid;
    flex: none;
    place-items: center;
    width: 44px;
    height: 44px;
    color: var(--setup-dim);
    border: 1px solid var(--setup-rule);
    border-radius: var(--radius);
    background: var(--workspace-sidebar);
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
