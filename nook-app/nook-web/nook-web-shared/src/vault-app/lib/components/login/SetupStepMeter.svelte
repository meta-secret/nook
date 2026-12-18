<!-- A quiet count of a setup stage's steps: one short segment per step. -->
<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { SetupMeterPosition } from './setup-shell'

  let { vault, position }: { vault: VaultState; position: SetupMeterPosition } =
    $props()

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
  const segments = $derived.by(() => {
    const steps: number[] = []
    for (let step = 1; step <= position.total; step += 1) steps.push(step)
    return steps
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
  {#each segments as segment (segment)}
    <span class="segment" class:reached={segment <= position.current}></span>
  {/each}
</span>

<style>
  .setup-step-meter {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 4px;
    margin-inline-start: auto;
  }
  .segment {
    width: 14px;
    height: 3px;
    background: var(--setup-rule);
  }
  .segment.reached {
    background: var(--setup-ink);
  }
  @media (forced-colors: active) {
    .segment {
      background: GrayText;
    }
    .segment.reached {
      background: CanvasText;
    }
  }
</style>
