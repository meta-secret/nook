<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import type { Snippet } from 'svelte'
  import { MediaQuery } from 'svelte/reactivity'
  import {
    CircleQuestionMark,
    Cloud,
    Fingerprint,
    KeyRound,
    LockKeyhole,
    MonitorSmartphone,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SetupDetail, type SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import DeviceLocations from './DeviceLocations.svelte'
  import './device-setup-layout.css'

  let {
    utilities,
    stageTitle,
    mobileHeadingId,
    target,
    vault,
    welcome = false,
    nested = false,
    receiving = false,
    fromInvite = false,
    connected = false,
  }: {
    utilities?: Snippet
    stageTitle?: string
    mobileHeadingId?: string
    target: SetupDiagramTarget
    vault: VaultState
    welcome?: boolean
    nested?: boolean
    receiving?: boolean
    fromInvite?: boolean
    connected?: SetupCloudBrand | false
  } = $props()
  const explanationId = $props.id()
  const phone = new MediaQuery('(width < 40rem)')
  const guided = $derived(!welcome || nested)
  const setup = $derived(guided && phone.current)
  const compact = $derived(welcome && !nested && phone.current)
  let detail = $state<SetupDetail>(SetupDetail.Closed)
  const expanded = $derived(detail === SetupDetail.Help)

  const help = new FormControlFocus<HTMLButtonElement>()
  let title = $state<HTMLHeadingElement>()

  // Check focus before the desktop trigger leaves the DOM.
  $effect.pre(() => {
    if (!phone.current) return
    if (document.activeElement === help.ref) {
      const heading = mobileHeadingId ? document.getElementById(mobileHeadingId) : title
      heading?.focus()
    }
    if (expanded) detail = SetupDetail.Closed
  })

  function toggleHelp(): void {
    detail = expanded ? SetupDetail.Closed : SetupDetail.Help
  }
</script>

<figure
  class="device-setup-layout"
  class:compact
  class:setup
  class:guided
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
      {#if receiving}
        <h1 bind:this={title} id="returning-user-heading" tabindex="-1">
          {vault.t(I18N_KEYS.FirstRunReturning)}
        </h1>
      {:else}
        <h1 bind:this={title} tabindex="-1">
          {!welcome && stageTitle ? stageTitle : vault.t(I18N_KEYS.FirstRunTitle)}
        </h1>
      {/if}
      {#if !phone.current}
        <Button
          {@attach help.attach}
          class="help"
          variant="plain"
          aria-label={vault.t(I18N_KEYS.FirstRunHowItWorks)}
          title={vault.t(I18N_KEYS.FirstRunHowItWorks)}
          aria-expanded={expanded}
          aria-controls={explanationId}
          {...welcome ? { 'data-testid': 'welcome-how-it-works' } : {}}
          onclick={toggleHelp}
        >
          <CircleQuestionMark size={18} strokeWidth={1.6} aria-hidden="true" />
        </Button>
      {/if}
      {#if utilities}<div class="heading-utilities">
          {@render utilities()}
        </div>{/if}
    </div>
    {#if compact}
      <div class="welcome-principles" data-testid="welcome-principles">
        <div class="principle" data-testid="welcome-passwordless">
          <Fingerprint size={22} aria-hidden="true" />
          <div>
            <h2 id="passwordless-login-heading">{vault.t(I18N_KEYS.FirstRunPasswordlessLogin)}</h2>
            <p id="passwordless-login-hint">{vault.t(I18N_KEYS.FirstRunPasswordlessDescription)}</p>
          </div>
        </div>
        <div class="principle">
          <MonitorSmartphone size={22} aria-hidden="true" />
          <div>
            <h2>{vault.t(I18N_KEYS.FirstRunDeviceKeysTitle)}</h2>
            <p>{vault.t(I18N_KEYS.FirstRunDeviceKeysDescription)}</p>
          </div>
        </div>
        <div class="principle">
          <LockKeyhole size={22} aria-hidden="true" />
          <div>
            <h2>{vault.t(I18N_KEYS.FirstRunEncryptedSyncTitle)}</h2>
            <p>{vault.t(I18N_KEYS.FirstRunGuideFaqEncryption)}</p>
          </div>
        </div>
      </div>
    {:else if !phone.current}
      <div
        class="explanation"
        id={explanationId}
        hidden={!expanded}
        {...welcome ? { 'data-testid': 'welcome-explanation' } : {}}
      >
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
    {/if}
    {#if welcome && !nested && !compact}
      <div class="mx-auto mt-5 max-w-sm" data-testid="welcome-passwordless">
        <h2
          id="passwordless-login-heading"
          class="mb-2 text-center text-xl leading-6 font-semibold tracking-tight text-balance max-[390px]:text-lg max-[390px]:leading-6"
        >
          {vault.t(I18N_KEYS.FirstRunPasswordlessLogin)}
        </h2>
        <p id="passwordless-login-hint" class="text-center text-sm text-balance text-muted-foreground max-sm:text-base">
          <strong class="block font-semibold text-foreground">{vault.t(I18N_KEYS.FirstRunNoPassword)}</strong>{' '}
          {vault.t(I18N_KEYS.FirstRunPasskeyExplanation)}
        </p>
      </div>
    {/if}
  </figcaption>
  <div
    class="architecture"
    data-testid={welcome ? 'welcome-diagram' : 'setup-diagram'}
  >
    <DeviceLocations
      {target}
      staticDevices={phone.current}
      {welcome}
      {vault}
      {receiving}
      {connected}
      {detail}
      onDetail={(mode: SetupDetail) => {
        detail = mode
      }}
    />
    <div class="setup-divider" aria-hidden="true"></div>
  </div>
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
    --dot-pitch: clamp(2.6px, 1vw - 0.6px, 3.8px);
    flex: none;
    flex-direction: column;
    padding-bottom: 1.5rem;
  }
  .compact figcaption {
    width: min(100%, 26rem);
  }
  .compact .caption-header {
    display: flex;
    align-items: flex-start;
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
  .architecture {
    display: contents;
  }
  .compact .architecture {
    display: block;
    order: -1;
    width: min(100%, 26rem);
    margin: 0 auto 1.5rem;
  }
  .compact h1 {
    font-size: clamp(1.875rem, 8.5vw, 2.375rem);
    font-weight: 700;
    letter-spacing: -0.025em;
    line-height: 1.1;
    text-align: start;
  }
  .welcome-principles {
    display: grid;
    gap: 1rem;
    margin-top: 1.25rem;
    text-align: start;
  }
  .principle {
    display: grid;
    grid-template-columns: 1.375rem minmax(0, 1fr);
    gap: 0.75rem;
  }
  .principle > :global(svg) {
    color: var(--success);
  }
  .principle h2 {
    font-size: 1.0625rem;
    font-weight: 700;
    line-height: 1.3;
  }
  .principle p {
    margin-top: 0.25rem;
    color: var(--setup-quiet);
    font-size: 1rem;
    line-height: 1.4;
    text-wrap: pretty;
  }
  .guided h1:not(:focus) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .guided .caption-header {
    display: flex;
    justify-content: space-between;
  }
  .guided .caption-header::before {
    content: none;
  }
  .guided .heading-utilities {
    margin-inline-start: auto;
  }
  .setup {
    --dot-pitch: clamp(2.6px, 0.8vw, 3.25px);
    display: flex;
    flex-direction: column;
  }
  .setup .architecture {
    display: block;
    order: -1;
  }
  .setup figcaption {
    width: 100%;
  }
  .setup h1 {
    font-size: 1.125rem;
    font-weight: 650;
    letter-spacing: -0.015em;
    line-height: 1.3;
    text-align: start;
  }
</style>
