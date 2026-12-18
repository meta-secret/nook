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
</script>

<span
  class="setup-step-meter"
  role="img"
  aria-label={label}
  data-testid="setup-step-meter"
  data-current={position.current}
  data-total={position.total}
>
  {label}
</span>

<style>
  .setup-step-meter {
    margin-inline-start: auto;
    color: var(--setup-quiet);
    font-size: 0.875rem;
    font-weight: 550;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
</style>
