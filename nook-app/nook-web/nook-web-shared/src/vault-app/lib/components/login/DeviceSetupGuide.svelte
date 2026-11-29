<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Check } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceSetupArchitecture from './DeviceSetupArchitecture.svelte'

  let {
    vault,
    step,
    selectedCloud,
    deviceCount = 0,
    inviteReady = false,
    complete = false,
    joinedDeviceName,
    children,
  }: {
    vault: VaultState
    step: 1 | 2 | 3
    selectedCloud?: string
    deviceCount?: number
    inviteReady?: boolean
    complete?: boolean
    joinedDeviceName?: string
    children?: Snippet
  } = $props()

  const joinedLabel = $derived.by(() => {
    const device = joinedDeviceName?.trim()
    if (!device) return vault.t(I18N_KEYS.FirstRunGuideDeviceJoined)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideNamedDeviceJoined,
      replacements: { device },
    }
    return vault.t(request)
  })
  const membership = $derived.by(() => {
    if (deviceCount === 1) return vault.t(I18N_KEYS.FirstRunGuideDeviceLinked)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideDevicesLinked,
      replacements: { count: String(deviceCount) },
    }
    return vault.t(request)
  })
  const labels = $derived([
    vault.t(
      complete || step > 1
        ? I18N_KEYS.FirstRunGuideDeviceReady
        : I18N_KEYS.FirstRunGuideLocalAccess,
    ),
    ((complete || step === 3) && selectedCloud?.trim()) ||
      vault.t(I18N_KEYS.FirstRunGuideCloudSync),
    complete
      ? joinedLabel
      : vault.t(
          inviteReady
            ? I18N_KEYS.FirstRunGuideLinkReady
            : I18N_KEYS.FirstRunGuideSecondDevice,
        ),
  ])
</script>

<div
  class="guide device-setup-layout"
  style:--column={step}
  data-testid="setup-guide"
>
  <DeviceSetupArchitecture {vault} />
  <div class="setup-panel">
    {#if complete}<h2>{vault.t(I18N_KEYS.FirstRunGuideSetupComplete)}</h2>{/if}
    <ol
      class="steps"
      aria-label={vault.t(I18N_KEYS.FirstRunGuideProgress)}
      style:--tick-focus={(step - 1) * 50 + '%'}
    >
      {#each labels as label, index (index)}
        {@const current = !complete && index + 1 === step}
        {@const done = complete || index + 1 < step}
        <li class:done {...current ? { 'aria-current': 'step' } : {}}>
          {#if current}<span class="step-pointer" aria-hidden="true"
            ></span>{/if}
          <span class="marker" aria-hidden="true"
            >{#if done}<Check size={18} />{:else}0{index + 1}{/if}</span
          >
          <span>{label}</span>
          {#if done}<span class="sr-only"
              >{vault.t(I18N_KEYS.FirstRunGuideComplete)}</span
            >{/if}
        </li>
      {/each}
    </ol>
  </div>
  {#if children}
    <div class="actions" data-testid="setup-actions">
      {@render children()}
    </div>
  {/if}
  {#if deviceCount > 0}
    <p class="membership" role="status" data-testid="setup-device-count">
      {membership}
    </p>
  {/if}
</div>

<style>
  .guide {
    position: relative;
    isolation: isolate;
    width: min(100%, 44rem);
    margin-inline: auto;
    background: var(--setup-canvas);
  }
  .guide::before {
    content: '';
    position: absolute;
    z-index: -2;
    inset: 0;
    background: var(--setup-canvas);
    box-shadow: 0 0 0 100vmax var(--setup-canvas);
    clip-path: inset(0 -100vmax);
    pointer-events: none;
  }
  .setup-panel {
    --marker: 44px;
    --diagram-gap: clamp(28px, 5vh, 44px);
    margin-top: var(--diagram-gap);
  }
  .setup-panel h2 {
    margin: 0 0 16px;
    font-size: 1.12rem;
    font-weight: 560;
  }
  .steps {
    position: relative;
    padding: 0;
    margin: 0;
    list-style: none;
    display: grid;
    grid-template-columns: var(--setup-columns);
  }
  .steps::before {
    content: '';
    position: absolute;
    pointer-events: none;
    inset-inline: calc(var(--end-track) / 2);
    top: calc(var(--marker) / 2 - 7px);
    height: 14px;
    --tick-spacing: 8px;
    background:
      repeating-linear-gradient(
          90deg,
          var(--setup-ink) 0 1px,
          transparent 1px calc(6 * var(--tick-spacing))
        )
        center / 100% 14px no-repeat,
      repeating-linear-gradient(
          90deg,
          var(--setup-signal) 0 1px,
          transparent 1px var(--tick-spacing)
        )
        center / 100% 7px no-repeat;
    opacity: 0.4;
  }
  .steps:has([aria-current='step'])::before {
    opacity: 1;
    mask-image: linear-gradient(
      90deg,
      #0002 calc(var(--tick-focus) - 85%),
      #0004 calc(var(--tick-focus) - 45%),
      #000 var(--tick-focus),
      #0004 calc(var(--tick-focus) + 45%),
      #0002 calc(var(--tick-focus) + 85%)
    );
  }
  .steps li {
    position: relative;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    padding-inline: 4px;
    text-align: center;
    color: var(--setup-quiet);
    font-size: 0.86rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .step-pointer {
    position: absolute;
    left: 50%;
    top: calc(0px - var(--diagram-gap));
    height: calc(var(--diagram-gap) - 6px);
    width: 2px;
    transform: translateX(-50%);
    background: var(--setup-quiet);
    pointer-events: none;
  }
  .step-pointer::after {
    content: '';
    position: absolute;
    left: 50%;
    bottom: 0;
    width: 9px;
    height: 9px;
    border: solid var(--setup-quiet);
    border-width: 0 2px 2px 0;
    transform: translateX(-50%) rotate(45deg);
  }
  .marker {
    box-shadow: 0 0 0 6px var(--setup-canvas);
    position: relative;
    display: grid;
    place-items: center;
    width: var(--marker);
    height: var(--marker);
    border-radius: 50%;
    border: 1px solid var(--setup-rule);
    background: var(--setup-canvas);
    font: 400 0.82rem var(--font-mono);
  }
  .steps [aria-current] {
    color: var(--setup-ink);
    font-weight: 560;
  }
  .steps [aria-current='step'] .marker {
    border: 2px solid #fc6701;
    background: var(--setup-signal);
    color: var(--setup-canvas);
  }
  .done .marker {
    border-color: var(--setup-quiet);
    color: var(--setup-ink);
  }
  .membership {
    margin-top: 16px;
    text-align: center;
    color: var(--setup-quiet);
    font: 0.72rem var(--font-mono);
  }

  .actions {
    --step-gap: calc(50% - (var(--laptop-width) + var(--phone-width)) / 4);
    --anchor: calc(
      var(--laptop-width) / 2 + (var(--column) - 1) * var(--step-gap)
    );
    position: relative;
    isolation: isolate;
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    margin: 20px var(--phone-inset) 0 var(--laptop-inset);
    border-top: 1px solid var(--setup-rule);
    padding: 20px 0 8px;
  }
  .actions > :global(:only-child) {
    width: 100%;
  }
  .actions::after {
    content: '';
    z-index: -1;
    position: absolute;
    inset: 0 0 -16px;
    border-image: linear-gradient(
        to bottom,
        var(--setup-action),
        var(--setup-action) calc(100% - 24px),
        transparent
      )
      fill 0 / 0 / 0 100vmax;
    pointer-events: none;
  }
  .actions::before {
    content: '';
    position: absolute;
    left: var(--anchor);
    top: -1px;
    transform: translateX(-50%);
    width: 40px;
    height: 2px;
    background: var(--setup-signal);
  }
  .actions > :global(button.nk-steel) {
    min-height: 44px;
    padding: 10px 20px;
    clip-path: none;
    background: var(--setup-signal);
    color: var(--setup-canvas);
    box-shadow: none;
    font-weight: 600;
  }
  .actions > :global(button.nk-steel:hover),
  .actions > :global(button.nk-steel:focus-visible) {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  @media (max-width: 540px) {
    .actions {
      flex-direction: column;
      align-items: stretch;
      padding-block: 16px 4px;
    }
  }
</style>
