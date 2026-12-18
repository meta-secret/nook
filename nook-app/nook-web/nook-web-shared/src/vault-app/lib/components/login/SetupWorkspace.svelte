<script lang="ts">
  import type { SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupShell from './SetupShell.svelte'

  let {
    vault,
    connected = false,
    labels,
    target,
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
    target: SetupDiagramTarget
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
  const guideId = $props.id()
  const first = $derived(receiving ? 4 : 1)
  const stageTitle = $derived.by(() => {
    const label = labels[step - first]
    return typeof label === 'string' ? label : vault.t(I18N_KEYS.FirstRunGuideProgress)
  })
</script>

<SetupShell
  {vault}
  {target}
  {connected}
  cloudPreview={!receiving && step > 1}
  {receiving}
  {fromInvite}
  {stageTitle}
  testId={receiving ? 'receiver-setup-guide' : 'setup-guide'}
  {...navigation ? { back: navigation } : {}}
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
  {#if complete}<h2 class="setup-heading">{vault.t(I18N_KEYS.FirstRunGuideSetupComplete)}</h2>{/if}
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
</SetupShell>

<style>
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
  /* A step row passed in as content keeps the shell row's distance to the
     heading below it. */
  .actions > :global(.setup-nav-row) {
    margin-bottom: -0.25rem;
  }
  @container setup (width < 32rem) {
    .vault-actions :global(.setup-vault-action) {
      padding-inline: 0.375rem;
    }
  }
  @media (width < 40rem) {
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
