<script lang="ts">
  import type { SetupCloudBrand } from './setup-cloud-service'
  import type { Snippet } from 'svelte'
  import { Check } from '@lucide/svelte'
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
    step,
    complete = false,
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
    step: 1 | 2 | 3 | 4 | 5
    complete?: boolean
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
  const axis = $derived(receiving ? (step === 4 ? 1 : 3) : step)
</script>

<div
  class="guide setup-page device-setup-layout"
  {@attach header?.attach}
  class:receiving
  class:complete
  class:local-ready={localReady}
  data-at={axis}
  style:--column={axis}
  data-testid={receiving ? 'receiver-setup-guide' : 'setup-guide'}
>
  {#snippet utilities()}<KeyringUtilities {vault} layout={KeyringUtilitiesLayout.Corner} />{/snippet}
  <DeviceSetupArchitecture
    {connected}
    {vault}
    {receiving}
    {fromInvite}
    stageTitle={labels[step - first] ?? vault.t(I18N_KEYS.FirstRunGuideProgress)}
    {...header?.compact ? {} : { utilities }}
  />
  <svelte:element
    this={navigation ? 'nav' : 'div'}
    class="setup-panel"
    {...navigation ? { 'aria-labelledby': `${guideId}-step-${step}` } : {}}
  >
    {#if complete}<h2>{vault.t(I18N_KEYS.FirstRunGuideSetupComplete)}</h2>{/if}
    <ol
      class="steps"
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
          <span class="step-label" id="{guideId}-step-{number}"
            >{#if done}<Check size={14} class="badge" aria-hidden="true" />{/if}{label}</span
          >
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
  </svelte:element>
  {#if children || membership || vaultActions}
    <div
      class="actions"
      class:anchored={!complete}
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
  }
  .setup-panel {
    margin-top: 0;
  }
  /* Step captions belong to the diagram: keep them tight under it. */
  /* Progress lives on the architecture labels: "my device", "my cloud"
     stay visible while the current place is underlined and passed ones
     are checked. The step list remains for assistive technology. */
  .steps {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .guide :global(.location-label) {
    padding-bottom: 0.3rem;
    border-bottom: 2px solid transparent;
  }
  .guide:not(.complete)[data-at='1'] :global(.source .location-label),
  .guide:not(.complete):not(.receiving)[data-at='2']
    :global(.cloud .location-label),
  .guide:not(.complete)[data-at='3'] :global(.location:last-child .location-label) {
    color: var(--setup-ink);
    font-weight: 600;
    border-bottom-color: var(--setup-emphasis, #fc6701);
  }
  .guide.complete :global(.location-label)::before,
  .guide.local-ready :global(.source .location-label)::before,
  .guide:is([data-at='2'], [data-at='3']) :global(.source .location-label)::before,
  .guide:not(.receiving)[data-at='3'] :global(.cloud .location-label)::before {
    content: '✓ ';
    color: var(--setup-ink);
  }
  .step-navigation,
  .setup-panel h2,
  .actions {
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
  }
  .step-navigation {
    display: flex;
    align-items: center;
    margin-block: 1.75rem 0.75rem;
  }
  .step-navigation:has(:global(.setup-skip:not(:only-child))) {
    gap: 0.5rem;
  }
  .step-navigation :global(.setup-skip) {
    margin-inline-start: auto;
    padding-inline: 0.875rem;
    border: 1px solid var(--setup-dim);
    text-decoration: none;
  }
  .step-navigation :global(.setup-skip:enabled:hover) {
    background: var(--setup-action);
    border-color: var(--setup-ink);
    color: var(--setup-ink);
  }
  .step-navigation :global(.setup-skip:disabled) {
    opacity: 0.55;
  }
  .step-navigation :global(.setup-dock-back) {
    border: 1px dashed var(--setup-dim);
    padding-inline: 0.875rem;
  }
  .step-navigation :global(.setup-dock-back:enabled:hover) {
    background: var(--setup-action);
    border-color: var(--setup-ink);
  }
  .step-navigation :global(.setup-dock-back:disabled) {
    opacity: 0.55;
  }
  @container setup (width < 32rem) {
    .step-navigation:has(:global(.setup-skip:not(:only-child))) {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      align-items: stretch;
    }
    .step-navigation:has(:global(.setup-skip:not(:only-child))) :global(button) {
      width: 100%;
      padding: 0.375rem;
      overflow-wrap: anywhere;
    }
    .step-navigation:has(:global(.setup-skip:not(:only-child))) :global(svg) {
      flex-shrink: 0;
    }
  }
  .setup-panel:has(.step-navigation) + .actions {
    margin-top: 0;
  }
  .setup-panel h2 {
    margin-block: var(--setup-row-gap);
    font-size: 1.12rem;
    font-weight: 560;
  }
  .steps {
    position: relative;
    padding: 0;
    margin: 0;
    list-style: none;
    display: grid;
    grid-template-columns: var(--sender-columns);
  }
  .receiving .steps {
    grid-template-columns: var(--receiver-columns);
  }
  .receiving .steps li:last-child {
    grid-column: 3;
  }
  .step-label {
    width: max-content;
    max-width: calc(100% - 0.25rem);
    text-wrap: balance;
  }
  .receiving .step-label {
    max-width: min(42vw, 20ch);
  }
  .steps li:first-child .step-label {
    align-self: start;
    text-align: start;
  }
  .steps li:last-child .step-label {
    align-self: end;
    text-align: end;
  }
  .step-label :global(.badge) {
    display: inline;
    margin-inline-end: 0.3rem;
    vertical-align: -2px;
    color: var(--setup-ink);
  }
  .steps li {
    position: relative;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    text-align: center;
    color: var(--setup-quiet);
    font-size: 0.86rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .steps [aria-current] {
    color: var(--setup-ink);
    font-weight: 560;
  }
  .steps [aria-current='step'] .step-label {
    padding-bottom: 0.3rem;
    border-bottom: 2px solid var(--setup-emphasis, #fc6701);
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
    --anchor: 50%;
    position: relative;
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    margin-block: var(--setup-row-gap) 0;
    padding: 20px 0 8px;
  }
  .guide:not(.receiving):has(.steps li:first-child[aria-current]) .actions {
    --anchor: var(--source-axis);
  }
  .guide:not(.receiving):has(.steps li:last-child[aria-current]) .actions {
    --anchor: calc(100% - var(--destination-inset));
  }
  .receiving .actions {
    --anchor: calc(var(--receiver-device) / 2);
  }
  .receiving:has(.steps li:last-child[aria-current]) .actions {
    --anchor: calc(100% - var(--receiver-cloud) / 2);
  }
  .actions > :global(:only-child) {
    width: 100%;
  }
  .actions:has(> :global(:is(.local-progress, .local-progress-row))) {
    margin-top: 0;
    padding-top: 1.25rem;
  }
  .guide :global(.locations) {
    padding-bottom: 14px;
  }
  .actions.anchored:not(:has(> :global(:is(.local-progress, .local-progress-row))))::before {
    content: '';
    position: absolute;
    --underline-width: min(40px, var(--marker));
    left: clamp(
      var(--underline-width) / 2,
      var(--anchor),
      100% - var(--underline-width) / 2
    );
    top: -1px;
    transform: translateX(-50%);
    width: var(--underline-width);
    height: 2px;
    background: var(--setup-signal);
  }
  @container setup (width < 32rem) {
    .vault-actions :global(.setup-vault-action) {
      padding-inline: 0.375rem;
    }
    .receiving .actions > :global(form) {
      flex-basis: auto;
    }
    .actions {
      flex-direction: column;
      align-items: stretch;
      padding-block: 16px 4px;
    }
  }
  @media (width < 40rem) {
    .guide {
      --setup-emphasis: var(--success);
      display: flex;
      flex-direction: column;
      width: min(100%, 26rem);
    }
    .guide :global(.locations) {
      margin-top: 0.75rem;
      padding-bottom: 0.5rem;
    }
    .guide .step-navigation {
      margin-block: 0.5rem 0;
    }
    .guide .step-navigation :global(.setup-dock-back),
    .guide .step-navigation :global(.setup-skip) {
      border: 0;
      padding-inline: 0.5rem;
    }
    .guide .actions {
      flex-direction: column;
      align-items: stretch;
      justify-content: flex-start;
      flex: 1 0 auto;
      margin-top: 0;
      padding: 0.75rem 0 0;
    }
    .guide .actions.anchored::before {
      display: none;
    }
    .actions > :global(:first-child:not(.local-progress-row, .local-progress)) {
      margin-top: auto;
    }
    .actions > :global(:is(.local-progress-row, .local-progress):first-child) {
      margin-bottom: auto;
    }
  }
</style>
