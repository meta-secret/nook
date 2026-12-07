<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Check } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceSetupArchitecture from './DeviceSetupArchitecture.svelte'

  let {
    vault,
    labels,
    step,
    complete = false,
    localReady = false,
    receiving = false,
    fromInvite = false,
    headingTitle,
    membership = '',
    vaultActions,
    navigation,
    children,
    footer,
  }: {
    vault: VaultState
    labels: readonly string[]
    step: 1 | 2 | 3 | 4 | 5
    complete?: boolean
    localReady?: boolean
    receiving?: boolean
    fromInvite?: boolean
    headingTitle?: string
    membership?: string
    vaultActions?: Snippet
    navigation?: Snippet
    children?: Snippet
    footer?: Snippet
  } = $props()
  const guideId = $props.id()
  const first = $derived(receiving ? 4 : 1)
</script>

<div
  class="guide device-setup-layout"
  class:receiving
  data-testid={receiving ? 'receiver-setup-guide' : 'setup-guide'}
>
  <DeviceSetupArchitecture
    {vault}
    {receiving}
    {fromInvite}
    {...headingTitle ? { headingTitle } : {}}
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
          <span class="marker" aria-hidden="true">
            0{number}{#if done}<Check size={13} class="badge" />{/if}
          </span>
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
    position: relative;
    isolation: isolate;
    width: min(100%, var(--setup-max-width));
    margin-inline: auto;
    background: var(--setup-canvas);
  }
  .setup-panel {
    margin-top: var(--setup-row-gap);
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
    margin-block: 0.5rem 0.75rem;
  }
  .step-navigation:has(:global(.setup-skip:not(:only-child))) {
    gap: 0.5rem;
  }
  .step-navigation :global(.setup-skip) {
    margin-inline-start: auto;
    padding-inline: 0.875rem;
    text-decoration: none;
  }
  .step-navigation :global(.setup-skip:enabled:hover) {
    background: var(--setup-action);
    color: var(--setup-ink);
  }
  .step-navigation :global(.setup-skip:disabled) {
    opacity: 0.55;
  }
  .step-navigation :global(.setup-dock-back) {
    padding-inline: 0.875rem;
  }
  .step-navigation :global(.setup-dock-back:enabled:hover) {
    background: var(--setup-action);
  }
  .step-navigation :global(.setup-dock-back:disabled) {
    opacity: 0.55;
  }
  @media (width < 36rem) {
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
    margin-block: 0 var(--setup-row-gap);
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
  .receiving .steps { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .step-label { max-width: 100%; text-wrap: balance; }
  .marker :global(.badge) {
    color: var(--setup-ink);
    position: absolute;
    right: -2px;
    bottom: -2px;
    background: var(--setup-canvas);
    border-radius: 50%;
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
  .marker {
    align-self: center;
    position: relative;
    display: grid;
    place-items: center;
    width: var(--marker);
    height: var(--marker);
    border-radius: 50%;
    background: var(--workspace-bubble);
    font: 550 0.82rem var(--font-sans);
  }
  .steps [aria-current] {
    color: var(--setup-ink);
    font-weight: 560;
  }
  .steps [aria-current='step'] .marker {
    background: var(--setup-signal);
    color: var(--setup-canvas);
  }
  .done .marker {
    background: var(--workspace-selected);
    color: var(--setup-ink);
  }
  .vault-footer {
    display: grid;
    width: 100%;
    min-width: 0;
    gap: 0.75rem;
  }
  .vault-footer.divided {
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
    border-radius: var(--radius);
    background: var(--setup-action);
    color: var(--setup-ink);
    font-size: 0.9375rem;
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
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
    position: relative;
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    margin-block: var(--setup-row-gap) 0;
    padding: 20px 0 8px;
  }
  .actions > :global(:only-child) {
    width: 100%;
  }
  .actions:has(> :global(.local-progress)) {
    padding-top: 0.5rem;
  }
  @media (max-width: 540px) {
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
</style>
