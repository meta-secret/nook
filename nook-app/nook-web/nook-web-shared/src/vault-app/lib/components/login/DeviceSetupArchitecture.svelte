<!-- Welcome leads with the product title. Guided steps name their stage for assistive technology. -->
<script lang="ts">
  import { WelcomeHeader } from '../app/welcome-header.svelte'
  import type { Snippet } from 'svelte'
  import { MediaQuery } from 'svelte/reactivity'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SetupDetail, type SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import DeviceLocations from './DeviceLocations.svelte'
  import WelcomePrinciples from './WelcomePrinciples.svelte'
  import { PrincipleAccess } from './welcome-principles'
  import './device-setup-layout.css'

  let {
    utilities,
    stageTitle,
    target,
    vault,
    welcome = false,
    nested = false,
    receiving = false,
    fromInvite = false,
    connected = false,
    cloudPreview = false,
  }: {
    utilities?: Snippet
    stageTitle?: string
    target: SetupDiagramTarget
    vault: VaultState
    welcome?: boolean
    nested?: boolean
    receiving?: boolean
    fromInvite?: boolean
    connected?: SetupCloudBrand | false
    cloudPreview?: boolean
  } = $props()
  const header = WelcomeHeader.current()
  const phone = new MediaQuery('(width < 40rem)')
  const hero = $derived(welcome && !nested)
  let detail = $state<SetupDetail>(SetupDetail.Closed)
</script>

<figure
  class="device-setup-layout setup-top"
  {@attach !hero && utilities && header ? header.showUtilities(utilities) : () => {}}
  class:hero
  class:guided={!hero}
  class:receiving
  aria-label={vault.t(
    receiving
      ? fromInvite
        ? I18N_KEYS.ReceiverDiagram
        : I18N_KEYS.ReceiverNeutralDiagram
      : I18N_KEYS.FirstRunLocalFirstDiagramDescription,
  )}
>
  {#if hero}
    <div class="welcome-title-row">
      <h1 class="welcome-title" tabindex="-1">{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
      {#if utilities}
        <div class="welcome-title-tools">{@render utilities()}</div>
      {/if}
    </div>
  {:else if utilities && !header}
    <div class="heading-utilities">{@render utilities()}</div>
  {/if}
  <div
    class="architecture"
    data-testid={welcome ? 'welcome-diagram' : 'setup-diagram'}
  >
    <DeviceLocations
      {target}
      staticDevices={phone.current}
      welcome={!receiving}
      {vault}
      {receiving}
      {connected}
      {detail}
      {...(hero || cloudPreview) ? { onDetail: (mode: SetupDetail) => { detail = mode } } : {}}
    />
    <div class="setup-divider" aria-hidden="true"></div>
  </div>
  <figcaption>
    {#if receiving}
      <h1 id="returning-user-heading" tabindex="-1">
        {vault.t(I18N_KEYS.FirstRunReturning)}
      </h1>
    {:else if !hero}
      <h1 tabindex="-1">
        {!welcome && stageTitle ? stageTitle : vault.t(I18N_KEYS.FirstRunTitle)}
      </h1>
    {/if}
    {#if hero}
      <WelcomePrinciples {vault} access={PrincipleAccess.Passkey} />
    {/if}
  </figcaption>
</figure>

<style>
  figure {
    display: flex;
    flex-direction: column;
    width: 100%;
    margin: 0 auto;
  }
  .heading-utilities {
    display: flex;
    justify-content: flex-end;
    min-height: 44px;
    --keyring-popover-max-width: calc(100vw - 2rem);
  }
  .architecture {
    display: block;
  }
  figcaption {
    width: 100%;
  }
  h1 {
    overflow-wrap: anywhere;
    text-align: start;
  }
  h1:focus-visible {
    outline: 1px solid var(--setup-rule);
    outline-offset: 3px;
  }
  .hero h1 {
    text-align: center;
    color: var(--setup-ink);
  }
  .guided h1:not(:focus) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .guided h1:focus {
    margin-top: 0.5rem;
    font-size: 1.125rem;
    font-weight: 650;
  }
  /* One dot pitch for the welcome and every later step, so the diagram keeps
     its size and place when the step changes. */
  @media (width < 40rem) {
    figure:not(.receiving) {
      --dot-pitch: clamp(2.6px, 1vw - 0.6px, 3.8px);
    }
  }
</style>
