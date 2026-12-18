<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { SetupMeterPosition } from './setup-shell'

  import { BookOpen, Check, Flag } from '@lucide/svelte'

  let {
    vault,
    position,
    icons = [BookOpen, Flag],
    completedThrough = 0,
  }: {
    vault: VaultState
    position: SetupMeterPosition
    icons?: readonly (typeof Flag)[]
    completedThrough?: number
  } = $props()

  const label = $derived.by(() => {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunStepMeter,
      replacements: {
        current: String(position.current),
        total: String(position.total),
      },
    }
    return vault.t(request)
  })
</script>

<span
  class="setup-step-meter"
  role="img"
  aria-label={label}
  data-testid="setup-step-meter"
  data-current={position.current}
  data-total={position.total}
>
  {#each icons as Milestone, index (index)}
    {@const done = index < completedThrough || index + 1 < position.current}
    {@const active = !done && index + 1 === position.current}
    {#if index}
      <svg class="trail" class:traveled={index < position.current} aria-hidden="true" viewBox="0 0 48 16" preserveAspectRatio="none">
        <path d="M1 8 C16 -6 32 22 47 8" vector-effect="non-scaling-stroke" />
      </svg>
    {/if}
    <span class="milestone" class:done class:active aria-hidden="true">
      {#if done}
        <Check size={16} strokeWidth={2.5} />
      {:else}
        <Milestone size={15} strokeWidth={2} />
      {/if}
    </span>
  {/each}
</span>

<style>
  .setup-step-meter {
    margin-inline-start: auto;
    display: flex;
    align-items: center;
    min-width: 0;
    gap: 3px;
    color: var(--setup-quiet);
  }
  .milestone {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    flex: none;
    border: 2px dotted currentColor;
    border-radius: 50%;
  }
  .active {
    width: 32px;
    height: 32px;
    color: var(--primary-foreground);
    background: var(--setup-signal);
    border-color: transparent;
    outline: 1px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .done {
    border-style: solid;
    border-width: 1px;
    color: var(--success);
  }
  .trail {
    width: 48px;
    min-width: 0;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-width: 2;
    stroke-dasharray: 0.1 5;
  }
  .trail:nth-child(4n) {
    transform: scaleY(-1);
  }
  .traveled {
    stroke: var(--success);
    stroke-dasharray: none;
  }
</style>
