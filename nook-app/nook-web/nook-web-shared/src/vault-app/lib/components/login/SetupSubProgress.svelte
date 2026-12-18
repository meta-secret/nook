<!-- Sub-step progress for one setup stage, with the stage's back control. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { LoaderCircle, type Flag } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupStepMeter from './SetupStepMeter.svelte'
  import { setupMeter, SetupMeterKind, type SetupMeter, type SetupMeterPosition } from './setup-shell'

  let {
    vault,
    label,
    labels,
    icons,
    current,
    meter,
    testId,
    completedThrough = 0,
    pending = false,
    pendingLabel = '',
    navigation,
  }: {
    vault: VaultState
    /** Accessible name of the stage these sub-steps belong to. */
    label: string
    labels: readonly string[]
    icons: readonly (typeof Flag)[]
    current: number
    meter?: SetupMeter
    testId: string
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
  } = $props()
  const progress = $derived.by(() => {
    if (meter) return meter
    const position: SetupMeterPosition = { current, total: labels.length }
    return setupMeter(position)
  })
</script>

{#if navigation || pending}
  <div class="setup-nav-row local-progress-row">
    {#if navigation}
      <nav class="step-navigation" aria-label={label} data-testid="setup-navigation">
        {@render navigation()}
      </nav>
    {/if}
    {#if pending}
      <span class="ms-auto flex items-center gap-2 text-sm text-muted-foreground" aria-hidden="true">
        <LoaderCircle class="shrink-0 motion-safe:animate-spin" size={16} />
        {pendingLabel}
      </span>
    {:else if progress.kind === SetupMeterKind.Shown}
      <SetupStepMeter {vault} {icons} {completedThrough} position={progress.position} />
    {/if}
  </div>
{/if}
<ol class="local-progress sr-only" role="list" data-testid={testId} aria-label={label}>
  {#each labels as caption, index (index)}
    {@const number = index + 1}
    {@const active = number === current && number > completedThrough}
    {@const complete = number <= completedThrough || number < current}
    <li {...active ? { "aria-current": "step" } : {}} class:complete class:pending={active && pending}>
      <span aria-hidden="true">0{number}</span>
      <span class="caption-text">{active && pending && pendingLabel ? pendingLabel : caption}</span>
      {#if complete}<span>({vault.t(I18N_KEYS.FirstRunGuideComplete)})</span>{/if}
    </li>
  {/each}
</ol>
