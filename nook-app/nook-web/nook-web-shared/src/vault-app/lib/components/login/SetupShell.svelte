<!-- The one frame for every setup step after the welcome. It owns the
     diagram, the navigation row, the heading, the content and the action
     dock, so each step keeps them in the same place. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { WelcomeHeader } from '../app/welcome-header.svelte'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
  import DeviceSetupArchitecture from './DeviceSetupArchitecture.svelte'
  import SetupStepMeter from './SetupStepMeter.svelte'
  import { focusHeadingOnEntry } from './focus-after-render'
  import type { SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import { NO_SETUP_METER, SetupMeterKind, type SetupMeter } from './setup-shell'

  let {
    vault,
    target,
    connected = false,
    cloudPreview = false,
    receiving = false,
    fromInvite = false,
    welcome = false,
    stageTitle = '',
    id,
    testId,
    titleId,
    title = '',
    summary = '',
    meter = NO_SETUP_METER,
    back,
    children,
    dock,
  }: {
    vault: VaultState
    target: SetupDiagramTarget
    connected?: SetupCloudBrand | false
    cloudPreview?: boolean
    receiving?: boolean
    fromInvite?: boolean
    /** The diagram belongs to the welcome's setup choices. */
    welcome?: boolean
    /** The stage's name for assistive technology. */
    stageTitle?: string
    id?: string
    testId?: string
    /** Names the step's region once a visible title is given. */
    titleId?: string
    title?: string
    /** One short line under the title. */
    summary?: string
    meter?: SetupMeter
    back?: Snippet
    children?: Snippet
    /** The lead action first, then smaller alternatives. */
    dock?: Snippet
  } = $props()
  const header = WelcomeHeader.current()
</script>

<section
  class="setup-shell setup-page device-setup-layout"
  class:receiving
  {id}
  data-testid={testId}
  data-target={target}
  {...title && titleId ? { 'aria-labelledby': titleId } : {}}
  {@attach header?.attach}
>
  {#snippet utilities()}<KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />{/snippet}
  <DeviceSetupArchitecture
    {target}
    {connected}
    {cloudPreview}
    {vault}
    {welcome}
    nested={welcome}
    {receiving}
    {fromInvite}
    {...stageTitle ? { stageTitle } : {}}
    {...header?.compact ? {} : { utilities }}
  />
  {#if back || meter.kind === SetupMeterKind.Shown}
    <div class="setup-nav-row" data-testid="setup-navigation">
      {@render back?.()}
      {#if meter.kind === SetupMeterKind.Shown}
        <SetupStepMeter {vault} position={meter.position} />
      {/if}
    </div>
  {/if}
  {#if title}
    <div class="setup-shell-head">
      <h2
        id={titleId}
        class="setup-heading"
        tabindex="-1"
        {@attach focusHeadingOnEntry}
      >
        {title}
      </h2>
      {#if summary}<p class="setup-summary">{summary}</p>{/if}
    </div>
  {/if}
  {#if children}
    <div class="setup-shell-body">{@render children()}</div>
  {/if}
  {#if dock}
    <div class="setup-shell-dock" data-testid="setup-dock">{@render dock()}</div>
  {/if}
</section>

<style>
  .setup-shell {
    container: setup / inline-size;
    display: flex;
    flex-direction: column;
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    padding-bottom: 1.5rem;
    text-align: start;
  }
  .setup-shell-body {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    min-width: 0;
  }
  .setup-shell-dock {
    display: grid;
    gap: 0.25rem;
    margin-top: 1.5rem;
  }
  @media (width < 40rem) {
    .setup-shell {
      width: min(100%, 26rem);
      padding-bottom: 0.5rem;
      /* Content stays at the top; the dock takes the thumb zone. */
      min-block-size: calc(
        100dvh - var(--app-header-height, 3.5rem) - 2.5rem -
          env(safe-area-inset-bottom)
      );
    }
    .setup-shell-body {
      flex: 1 0 auto;
    }
    .setup-shell-dock {
      margin-top: auto;
      padding-top: 1.5rem;
    }
  }
</style>
