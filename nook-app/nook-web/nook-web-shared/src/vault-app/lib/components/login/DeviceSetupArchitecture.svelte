<script lang="ts">
  import SetupDiagramTitle from './SetupDiagramTitle.svelte'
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
  const phone = new MediaQuery('(width < 40rem)')
  const hero = $derived(welcome && !nested)
  let detail = $state<SetupDetail>(SetupDetail.Closed)
</script>

<figure
  class="device-setup-layout setup-top"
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
  <SetupDiagramTitle {vault} {...utilities ? { utilities } : {}} />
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
  {#if hero}
    <figcaption>
      <WelcomePrinciples {vault} access={PrincipleAccess.Passkey} />
    </figcaption>
  {:else if !receiving && stageTitle}
    <figcaption><h2 class="sr-only">{stageTitle}</h2></figcaption>
  {/if}
</figure>

<style>
  figure {
    display: flex;
    flex-direction: column;
    width: 100%;
    margin: 0 auto;
  }
  /* One dot pitch for the welcome and every later step, so the diagram keeps
     its size and place when the step changes. */
  @media (width < 40rem) {
    figure:not(.receiving) {
      --dot-pitch: clamp(2.6px, 1vw - 0.6px, 3.8px);
    }
  }
</style>
