<script lang="ts">
  import DeviceLocations from '../login/DeviceLocations.svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { IdentityTotals } from './identity-card-model'

  let {
    vault,
    totals,
    showStats = true,
  }: {
    vault: VaultState
    totals: IdentityTotals
    showStats?: boolean
  } = $props()

  type OutputPair = {
    readonly label: I18nKey
    readonly value: number
    readonly live: boolean
  }

  const output = $derived<OutputPair[]>([
    {
      label: I18N_KEYS.WorkspaceStatsIdentities,
      value: totals.identities,
      live: false,
    },
    { label: I18N_KEYS.WorkspaceStatsKeys, value: totals.keys, live: false },
    {
      label: I18N_KEYS.WorkspaceStatsVaults,
      value: totals.vaults,
      live: false,
    },
    {
      label: I18N_KEYS.WorkspaceStatsUnlocked,
      value: totals.unlocked,
      live: totals.unlocked > 0,
    },
  ])
</script>

<section
  class="keyring-overview"
  aria-labelledby="keyring-heading"
  data-testid="identities-hero"
>
  <div>
    <h1 id="keyring-heading">{vault.t(I18N_KEYS.WorkspaceIdentitiesTitle)}</h1>
    {#if showStats}
      <dl class="keyring-totals" data-testid="identities-stats">
        {#each output as pair (pair.label)}
          <div>
            <dt>{vault.t(pair.label)}</dt>
            <dd class:unlocked={pair.live}>{pair.value}</dd>
          </div>
        {/each}
      </dl>
    {/if}
  </div>
  <figure aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}>
    <DeviceLocations {vault} compact />
  </figure>
</section>

<style>
  .keyring-overview {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(15rem, 23rem);
    align-items: center;
    gap: 1.5rem;
    padding: clamp(1rem, 3vw, 1.75rem);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--workspace-sidebar);
  }
  h1 {
    color: var(--foreground);
    font-size: clamp(1.5rem, 3vw, 2rem);
    line-height: 1.16;
    font-weight: 600;
    letter-spacing: -0.035em;
  }
  .keyring-totals {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem clamp(1rem, 2.2vw, 1.75rem);
    margin: 0.875rem 0 0;
  }
  .keyring-totals > div {
    display: grid;
    gap: 2px;
  }
  dt {
    color: var(--muted-foreground);
    font-size: 0.75rem;
  }
  dd {
    grid-row: 1;
    color: var(--foreground);
    font-size: 1.125rem;
    line-height: 1.2;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .unlocked {
    color: var(--success);
  }
  figure {
    margin: 0;
    min-width: 0;
  }
  @media (width < 48rem) {
    .keyring-overview {
      grid-template-columns: minmax(0, 1fr);
      gap: 1rem;
    }
    figure {
      padding-top: 1rem;
      border-top: 1px solid var(--border);
    }
  }
</style>
