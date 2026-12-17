<script lang="ts">
  import type { SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { WelcomeHeader } from '../app/welcome-header.svelte'
  import DeviceSetupArchitecture from './DeviceSetupArchitecture.svelte'
  import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
  import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'

  let {
    vault,
    connected = false,
    labels,
    target,
    step,
    complete = false,
    choosingSync = false,
    localReady = false,
    receiving = false,
    fromInvite = false,
    membership = '',
    vaultActions,
    navigation,
    children,
    footer,
  }: {
    vault: VaultState
    connected?: SetupCloudBrand | false
    labels: readonly string[]
    target: SetupDiagramTarget
    step: 1 | 2 | 3 | 4 | 5
    complete?: boolean
    choosingSync?: boolean
    localReady?: boolean
    receiving?: boolean
    fromInvite?: boolean
    membership?: string
    vaultActions?: Snippet
    navigation?: Snippet
    children?: Snippet
    footer?: Snippet
  } = $props()
  const header = WelcomeHeader.current()
  const guideId = $props.id()
  const first = $derived(receiving ? 4 : 1)
  const stageTitle = $derived.by(() => {
    const label = labels[step - first]
    return typeof label === 'string' ? label : vault.t(I18N_KEYS.FirstRunGuideProgress)
  })
</script>

<div
  class="guide setup-page device-setup-layout"
  {@attach header?.attach}
  class:receiving
  data-target={target}
  data-testid={receiving ? 'receiver-setup-guide' : 'setup-guide'}
>
  {#snippet utilities()}<KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />{/snippet}
  <DeviceSetupArchitecture
    {...choosingSync ? { mobileHeadingId: 'choose-storage-heading' } : {}}
    {target}
    {connected}
    {vault}
    {receiving}
    {fromInvite}
    {stageTitle}
    {...header?.compact ? {} : { utilities }}
  />
  <svelte:element
    this={navigation ? 'nav' : 'div'}
    class="setup-panel"
    {...navigation ? { 'aria-labelledby': `${guideId}-step-${step}` } : {}}
  >
    <ol
      class="steps sr-only"
      start={first}
      aria-label={vault.t(I18N_KEYS.FirstRunGuideProgress)}
      {...receiving ? { 'data-testid': 'receiver-steps' } : {}}
    >
      {#each labels as label, index (index)}
        {@const number = first + index}
        {@const current = !complete && number === step}
        {@const done =
          complete || number < step || (number === 1 && localReady)}
        <li class:done {...current ? { 'aria-current': 'step' } : {}}>
          <span class="step-label" id="{guideId}-step-{number}">{label}</span>
          {#if done}<span class="sr-only"
              >{vault.t(I18N_KEYS.FirstRunGuideComplete)}</span
            >{/if}
        </li>
      {/each}
    </ol>
    {#if navigation}
      <div class="step-navigation" data-testid="setup-navigation">
        {@render navigation()}
      </div>
    {/if}
    {#if complete}<h2>{vault.t(I18N_KEYS.FirstRunGuideSetupComplete)}</h2>{/if}
  </svelte:element>
  {#if children || membership || vaultActions}
    <div
      class="actions"
      data-testid={receiving ? 'receiver-actions' : 'setup-actions'}
    >
      {@render children?.()}
      {#if membership || vaultActions}
        <div
          class="vault-footer"
          class:divided={!!children}
          data-testid="setup-vault-footer"
        >
          {#if membership}
            <p role="status" data-testid="setup-device-count">{membership}</p>
          {/if}
          {#if vaultActions}
            <div class="vault-actions">{@render vaultActions()}</div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  {#if footer}<div class="membership receiver-footer">
      {@render footer()}
    </div>{/if}
</div>

<style>
  .guide {
    container: setup / inline-size;
    position: relative;
    isolation: isolate;
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    background: var(--setup-canvas);
    display: flex;
    flex-direction: column;
  }
  .setup-panel {
    padding-top: 0.25rem;
  }
  .step-navigation {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 1rem;
  }
  .step-navigation :global(.setup-skip) {
    margin-inline-start: auto;
    padding-inline: 0.5rem;
    border: 0;
    text-decoration: none;
  }
  .step-navigation :global(.setup-skip:disabled) {
    opacity: 0.55;
  }
  .setup-panel h2 {
    margin-bottom: 1rem;
    font-size: 1.375rem;
    font-weight: 600;
    line-height: 1.2;
  }
  .vault-footer {
    display: grid;
    width: 100%;
    min-width: 0;
    gap: 0.75rem;
  }
  .vault-footer.divided {
    border-top: 1px solid var(--setup-rule);
    padding-top: 0.75rem;
  }
  .vault-footer p {
    margin: 0;
    color: var(--setup-quiet);
    font: 0.75rem/1.4 var(--font-mono);
  }
  .vault-actions {
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: 0.5rem;
  }
  .vault-actions :global(.setup-vault-action) {
    border-radius: var(--button-radius-compact);
    min-height: 44px;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--setup-dim);
    background: var(--setup-action);
    color: var(--setup-ink);
    font-size: 0.9375rem;
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .vault-actions :global(.setup-vault-action:hover) {
    border-color: var(--setup-ink);
  }
  .vault-actions :global(.setup-vault-action:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .membership {
    margin-top: 16px;
    text-align: center;
    color: var(--setup-quiet);
    font: 0.72rem var(--font-mono);
  }

  .receiver-footer {
    display: grid;
    justify-items: center;
    gap: 0.2rem;
  }
  .receiver-footer :global(button) {
    min-height: 44px;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .actions {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    flex: 1 0 auto;
  }
  .guide :global(.locations) {
    padding-bottom: 0.5rem;
  }
  @container setup (width < 32rem) {
    .vault-actions :global(.setup-vault-action) {
      padding-inline: 0.375rem;
    }
  }
  @media (width < 40rem) {
    .guide {
      width: min(100%, 26rem);
    }
    .guide :global(.locations) {
      margin-top: 0.75rem;
    }
    .actions > :global(.setup-dock-row:last-child) {
      display: flex;
      flex-direction: column;
      align-items: stretch;
      flex: 1 0 auto;
    }
    .actions > :global(.setup-dock-row:last-child > .setup-dock-controls:last-child) {
      margin-top: auto;
    }
  }
</style>
