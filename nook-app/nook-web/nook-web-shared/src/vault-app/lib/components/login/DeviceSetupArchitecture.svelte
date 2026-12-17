<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { untrack, type Snippet } from 'svelte'
  import { MediaQuery } from 'svelte/reactivity'
  import NookLogo from '../NookLogo.svelte'
  import { LogoSize } from '../nook-logo-state'
  import {
    ChevronDown,
    CircleQuestionMark,
    Cloud,
    KeyRound,
    LockKeyhole,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SetupDetail } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import DeviceLocations from './DeviceLocations.svelte'
  import './device-setup-layout.css'

  let {
    utilities,
    vault,
    welcome = false,
    receiving = false,
    fromInvite = false,
    connected = false,
  }: {
    utilities?: Snippet
    vault: VaultState
    welcome?: boolean
    receiving?: boolean
    fromInvite?: boolean
    connected?: SetupCloudBrand | false
  } = $props()
  const explanationId = $props.id()
  const phone = new MediaQuery('(width < 40rem)')
  const compact = $derived(welcome && phone.current)
  let diagram = $state<HTMLDivElement>()
  let detail = $state<SetupDetail>(SetupDetail.Closed)
  const expanded = $derived(compact ? detail !== SetupDetail.Closed : detail === SetupDetail.Help)

  // Keep a focused desktop control visible when the diagram becomes a disclosure.
  $effect.pre(() => {
    if (compact && diagram?.contains(document.activeElement) && untrack(() => detail) === SetupDetail.Closed) {
      detail = SetupDetail.Help
    }
  })

  function toggleHelp(): void {
    detail = expanded ? SetupDetail.Closed : SetupDetail.Help
  }
</script>

<figure
  class="device-setup-layout"
  class:compact
  class:receiving
  aria-label={vault.t(
    receiving
      ? fromInvite
        ? I18N_KEYS.ReceiverDiagram
        : I18N_KEYS.ReceiverNeutralDiagram
      : I18N_KEYS.FirstRunLocalFirstDiagramDescription,
  )}
>
  <figcaption class:has-utilities={!!utilities}>
    <div class="caption-header">
      {#if compact}
        <div class="emblem" data-testid="welcome-emblem" aria-hidden="true">
          <NookLogo size={LogoSize.Large} alt="" />
        </div>
      {/if}
      {#if receiving}
        <h1 id="returning-user-heading" tabindex="-1">
          {vault.t(I18N_KEYS.FirstRunReturning)}
        </h1>
      {:else}
        <h1>{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
      {/if}
      <Button
        class="help"
        variant="plain"
        aria-label={vault.t(I18N_KEYS.FirstRunHowItWorks)}
        title={vault.t(I18N_KEYS.FirstRunHowItWorks)}
        aria-expanded={expanded}
        aria-controls={compact ? explanationId + '-diagram' : explanationId}
        {...welcome ? { 'data-testid': 'welcome-how-it-works' } : {}}
        onclick={toggleHelp}
      >
        {#if compact}
          {vault.t(I18N_KEYS.FirstRunHowItWorks)}
          <ChevronDown size={18} aria-hidden="true" />
        {:else}
          <CircleQuestionMark size={18} strokeWidth={1.6} aria-hidden="true" />
        {/if}
      </Button>
      {#if utilities}<div class="heading-utilities">
          {@render utilities()}
        </div>{/if}
    </div>
    {#if !compact}{@render explanation()}{/if}
  </figcaption>
  <div
    bind:this={diagram}
    class={compact ? '' : 'contents'}
    id={explanationId + '-diagram'}
    hidden={compact && !expanded}
    {...welcome ? { 'data-testid': 'welcome-diagram' } : {}}
  >
    <DeviceLocations
      {welcome}
      {vault}
      {receiving}
      {connected}
      {detail}
      onDetail={(mode: SetupDetail) => {
        detail = compact && mode === SetupDetail.Closed ? SetupDetail.Help : mode
      }}
    />
    {#if compact}{@render explanation()}{/if}
    <div class="setup-divider" aria-hidden="true"></div>
  </div>
</figure>

{#snippet explanation()}
  <div class="explanation" id={explanationId} hidden={detail !== SetupDetail.Help}>
    {#if !receiving}
      <div class="comparison">
        <p>{vault.t(I18N_KEYS.FirstRunGuideHostedSync)}</p>
        <p>{vault.t(I18N_KEYS.FirstRunGuideNookSync)}</p>
      </div>
    {/if}
    <p class="intro">{vault.t(I18N_KEYS.FirstRunGuideFaqIntro)}</p>
    <p class="principles">
      <span
        ><LockKeyhole size={17} aria-hidden="true" /><span
          >{vault.t(I18N_KEYS.FirstRunGuideFaqEncryption)}</span
        ></span
      >
      {#if receiving}
        <span
          ><Cloud size={17} aria-hidden="true" /><span
            >{vault.t(I18N_KEYS.FirstRunGuideFaqStorage)}</span
          ></span
        >
      {/if}
      <span
        ><KeyRound size={17} aria-hidden="true" /><span
          >{vault.t(I18N_KEYS.FirstRunGuideFaqAccess)}</span
        ></span
      >
    </p>
  </div>
{/snippet}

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
    grid-template-columns: minmax(0, 1fr) minmax(0, max-content) minmax(
        90px,
        1fr
      );
  }
  .has-utilities :global(.help),
  .heading-utilities {
    grid-column: 3;
    grid-row: 1;
  }
  .heading-utilities {
    justify-self: end;
    --keyring-popover-max-width: calc(100vw - 2rem);
  }
  h1 {
    overflow-wrap: anywhere;
    text-wrap: balance;
    text-align: center;
    font-size: clamp(1.6rem, 4.1vw, 2.7rem);
    font-weight: 440;
    letter-spacing: -0.052em;
    line-height: 1.08;
  }
  .caption-header > :global(.help) {
    display: grid;
    flex: none;
    place-items: center;
    width: 44px;
    height: 44px;
    color: var(--setup-dim);
  }
  .caption-header > :global(.help:hover),
  .caption-header > :global(.help:focus-visible),
  .caption-header > :global(.help[aria-expanded='true']) {
    color: var(--setup-ink);
  }
  .explanation {
    width: min(41ch, 100%);
    contain: inline-size;
    margin-top: 16px;
    color: var(--setup-quiet);
  }
  .comparison {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 10rem), 1fr));
    gap: 1rem;
    margin-bottom: 1rem;
    font-size: 0.875rem;
    text-wrap: pretty;
  }
  .comparison p {
    padding-inline-start: 0.75rem;
    border-inline-start: 2px dotted var(--setup-dim);
  }
  .comparison p:last-child {
    color: var(--setup-ink);
    border-color: var(--setup-signal);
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
  .compact {
    position: relative;
    display: flex;
    flex: 1 0 auto;
    flex-direction: column;
    justify-content: center;
    padding-block: clamp(1rem, 4svh, 3rem) 1.25rem;
  }
  .compact figcaption {
    width: 100%;
  }
  .compact .caption-header {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .compact .caption-header::before {
    content: none;
  }
  .compact .heading-utilities {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
  }
  .emblem {
    display: grid;
    margin-bottom: clamp(0.5rem, 2svh, 1rem);
  }
  .emblem :global(.nook-logo) {
    width: clamp(5rem, min(34vw, 16svh), 9rem);
    height: auto;
    aspect-ratio: 1;
  }
  .compact h1 {
    max-width: 12ch;
    font-size: clamp(2.25rem, 10.5vw, 3.125rem);
    font-weight: 700;
    line-height: 1.03;
  }
  .compact .caption-header > :global(.help) {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    width: auto;
    padding-inline: 0.75rem;
    font-size: 1rem;
    color: var(--setup-quiet);
  }
  .compact :global(.help[aria-expanded='true'] svg) {
    rotate: 180deg;
  }
  .compact .explanation {
    margin: 0 auto 1.25rem;
  }
  .compact .comparison,
  .compact .principles {
    font-size: 1rem;
  }
</style>
