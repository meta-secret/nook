<script lang="ts">
  import { ArrowRightLeft, Cloud, Laptop, MonitorSmartphone } from '@lucide/svelte'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../../generated/i18n-keys'
  import { CipherField } from '$lib/components/ui/cipher'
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
    { label: I18N_KEYS.WorkspaceStatsVaults, value: totals.vaults, live: false },
    {
      label: I18N_KEYS.WorkspaceStatsUnlocked,
      value: totals.unlocked,
      live: totals.unlocked > 0,
    },
  ])

  /** Output digits, zero-padded as a terminal prints them: 01, 02, 12. */
  function digits(value: number): string {
    return String(value).padStart(2, '0')
  }
</script>

<section
  class="nk-frame-tab nk-terminal-hero"
  aria-labelledby="identities-hero-title"
  data-testid="identities-hero"
>
  <h1 id="identities-hero-title" class="sr-only">
    {vault.t(I18N_KEYS.WorkspaceIdentitiesTitle)}
  </h1>
  <div class="nk-terminal-main">
    <p class="nk-terminal-prompt">
      <span class="nk-terminal-path"
        >{vault.t(I18N_KEYS.WorkspaceIdentitiesPromptPath)}</span
      >
      <span class="nk-terminal-sigil" aria-hidden="true">$</span>
      <span class="nk-terminal-command"
        >{vault.t(I18N_KEYS.WorkspaceIdentitiesPromptCommand)}</span
      ><span class="nk-caret" aria-hidden="true"></span>
    </p>
    {#if showStats}
      <dl class="nk-terminal-output" data-testid="identities-stats">
        {#each output as pair (pair.label)}
          <div class="nk-terminal-pair" class:nk-terminal-live={pair.live}>
            <dt>{vault.t(pair.label)}</dt>
            <dd>{digits(pair.value)}</dd>
          </div>
        {/each}
      </dl>
    {/if}
  </div>
  <CipherField
    class="nk-terminal-armor"
    rows={3}
    columns={128}
    crawl
    intervalMs={250}
  />
  <figure
    class="nk-terminal-diagram"
    aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}
  >
    {#snippet connector()}
      <span class="nk-terminal-link" aria-hidden="true">
        <ArrowRightLeft size={14} />
      </span>
    {/snippet}
    <span class="nk-terminal-location">
      <Laptop aria-hidden="true" size={21} />
      {vault.t(I18N_KEYS.FirstRunGuideMyDevice)}
    </span>
    {@render connector()}
    <span class="nk-terminal-location">
      <Cloud aria-hidden="true" size={21} />
      {vault.t(I18N_KEYS.FirstRunGuideMyCloud)}
    </span>
    {@render connector()}
    <span class="nk-terminal-location">
      <MonitorSmartphone aria-hidden="true" size={21} />
      {vault.t(I18N_KEYS.FirstRunGuideAnotherDevice)}
    </span>
  </figure>
</section>
