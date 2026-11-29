<script lang="ts">
  import type { Snippet } from 'svelte'
  import { ArrowLeftRight, Check, Laptop, Smartphone } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceSetupVaultCopy from './DeviceSetupVaultCopy.svelte'

  let {
    vault,
    step,
    complete = false,
    vaultName = '',
    children,
  }: {
    vault: VaultState
    step: 1 | 2 | 3
    complete?: boolean
    vaultName?: string
    children: Snippet
  } = $props()

  const labels = [
    I18N_KEYS.FirstRunGuideLocalAccess,
    I18N_KEYS.FirstRunGuideCloudSync,
    I18N_KEYS.FirstRunGuideSecondDevice,
  ] as const
</script>

{#snippet deviceCard()}
  <div class="device-card">
    <DeviceSetupVaultCopy
      {vault}
      {vaultName}
      caption={vault.t(I18N_KEYS.FirstRunGuideOfflineCopy)}
    />
  </div>
{/snippet}

<div class="guide" style:--step={step} data-testid="setup-guide">
  <figure aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}>
    <h1>{vault.t(I18N_KEYS.FirstRunTitle)}</h1>
    <div class="locations">
      <div class="device">
        <span class="device-label"
          ><Laptop size={16} aria-hidden="true" />{vault.t(
            I18N_KEYS.JoinThisDevice,
          )}</span
        >
        {@render deviceCard()}
      </div>
      <div class="cloud">
        <span
          ><ArrowLeftRight size={16} aria-hidden="true" />{vault.t(
            I18N_KEYS.FirstRunLocalFirstStorage,
          )}</span
        >
      </div>
      <div class="device">
        <span class="device-label"
          ><Smartphone size={16} aria-hidden="true" />{vault.t(
            I18N_KEYS.FirstRunGuideAnotherDevice,
          )}</span
        >
        {@render deviceCard()}
      </div>
    </div>
  </figure>

  <ol class="steps" aria-label={vault.t(I18N_KEYS.FirstRunGuideProgress)}>
    {#each labels as label, index (label)}
      {@const done = complete || index + 1 < step}
      <li
        {...!complete && index + 1 === step ? { 'aria-current': 'step' } : {}}
      >
        <span class="marker" aria-hidden="true">
          {#if done}<Check size={18} />{:else}0{index + 1}{/if}
        </span>
        {vault.t(label)}
        {#if done}<span class="sr-only"
            >{vault.t(I18N_KEYS.FirstRunGuideComplete)}</span
          >{/if}
      </li>
    {/each}
  </ol>
  <div class="actions" data-testid="setup-actions">
    {@render children()}
  </div>
</div>

<style>
  .guide {
    --gap: clamp(1.5rem, 4vh, 2.75rem);
    --surface: var(--secondary);
    width: min(100%, 44rem);
    margin-inline: auto;
    color: var(--foreground);
  }
  figure {
    margin: 0;
    padding: clamp(1rem, 3vw, 1.5rem) 1rem;
    border: 1px solid var(--border);
    background: var(--card);
  }
  h1 {
    margin: 0 0 clamp(1.25rem, 3vw, 2rem);
    font-size: clamp(1.75rem, 4.4vw, 2.7rem);
    font-weight: 550;
    line-height: 1.1;
    letter-spacing: -0.045em;
    text-align: center;
    text-wrap: balance;
  }
  .locations {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(6.5rem, 1fr) minmax(0, 1fr);
    align-items: end;
  }
  .device-label,
  .cloud span {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.4rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .device-label {
    margin-bottom: 0.6rem;
  }
  .device-card {
    display: flex;
    align-items: center;
    min-height: 4.5rem;
    padding: 0.65rem;
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .cloud {
    min-height: 4.5rem;
    display: flex;
    align-items: center;
    gap: 0.45rem;
  }
  .cloud::before,
  .cloud::after {
    content: '';
    flex: 1;
    border-top: 1px solid var(--muted-foreground);
  }
  .steps {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: var(--gap) 0 1rem;
    list-style: none;
    padding: 0;
    background: repeating-linear-gradient(
        90deg,
        var(--border) 0 1px,
        transparent 1px 7px
      )
      left 1.2rem / 100% 0.35rem no-repeat;
  }
  li {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.55rem;
    padding-inline: 0.2rem;
    color: var(--muted-foreground);
    font-size: 0.875rem;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .marker {
    display: grid;
    place-items: center;
    width: 2.75rem;
    aspect-ratio: 1;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--background);
    box-shadow: 0 0 0 6px var(--background);
    font-family: var(--font-mono);
  }
  li[aria-current] {
    font-weight: 650;
    color: var(--foreground);
  }
  li[aria-current] .marker {
    background: var(--primary);
    color: var(--primary-foreground);
  }
  li[aria-current]::before,
  li[aria-current]::after {
    content: '';
    position: absolute;
    left: 50%;
    color: var(--muted-foreground);
  }
  li[aria-current]::before {
    bottom: calc(100% + 0.4rem);
    height: calc(var(--gap) - 0.4rem);
    border-left: 1px solid;
  }
  li[aria-current]::after {
    bottom: calc(100% + 0.4rem);
    width: 0.5rem;
    height: 0.5rem;
    border: solid;
    border-width: 0 1px 1px 0;
    transform: translateX(-45%) rotate(45deg);
  }
  .actions {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 1rem;
    padding: 1.25rem;
    background: var(--surface);
  }
  .actions > :global(button.nk-steel) {
    clip-path: none;
    background: var(--primary);
    color: var(--primary-foreground);
    box-shadow: none;
    font-weight: 650;
  }
  .actions > :global(button.nk-steel:hover),
  .actions > :global(button.nk-steel:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }
  .actions::before {
    content: '';
    position: absolute;
    top: 0;
    left: calc((var(--step) - 0.5) * 100% / 3);
    width: 0.7rem;
    height: 0.7rem;
    background: inherit;
    transform: translate(-50%, -50%) rotate(45deg);
  }
  @media (max-width: 37.5rem) {
    .locations {
      grid-template-columns: 1fr;
    }
    .device {
      width: min(100%, 17rem);
      justify-self: center;
    }
    .cloud {
      flex-direction: column;
      min-height: 3.35rem;
      gap: 0.2rem;
      margin-bottom: 0.35rem;
    }
    .cloud::before,
    .cloud::after {
      border-top: 0;
      border-left: 1px solid var(--muted-foreground);
    }
    .cloud :global(svg) {
      transform: rotate(90deg);
    }
    .actions {
      align-items: stretch;
      flex-direction: column;
      padding: 1rem;
    }
  }
</style>
