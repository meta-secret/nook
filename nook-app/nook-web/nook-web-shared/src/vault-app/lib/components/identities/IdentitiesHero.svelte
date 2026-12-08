<script lang="ts">
  import { ArrowRightLeft, ChevronRight, Tag } from '@lucide/svelte'
  import VaultPictogram from '../login/VaultPictogram.svelte'
  import { PictogramKind } from '../login/pictogram-kind'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../../generated/i18n-keys'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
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
  <div class="nk-terminal-main">
    <div class="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1">
      <h1 id="identities-hero-title" class="text-lg font-semibold">
        {vault.t(I18N_KEYS.WorkspaceIdentitiesTitle)}
      </h1>
      {#if vault.isAuthenticated && simpleReleaseArchive.supported}
        <nav aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}>
          <a
            class="inline-flex min-h-11 items-center gap-1.5 rounded-md px-2 text-sm font-medium text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
            data-testid="dashboard-nook-versions"
            href={simpleReleaseArchive.localizedHref(vault.locale)}
            onclick={simpleReleaseArchive.open}
          >
            <Tag class="size-4" aria-hidden="true" />
            {vault.t(I18N_KEYS.ReleaseCatalogVersions)}
            <ChevronRight class="size-3.5" aria-hidden="true" />
          </a>
        </nav>
      {/if}
    </div>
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
      <span class="nk-terminal-symbol">
        <VaultPictogram
          kind={PictogramKind.Device}
          label={vault.t(I18N_KEYS.FirstRunGuideEncryptedCopy)}
        />
      </span>
      {vault.t(I18N_KEYS.FirstRunGuideMyDevice)}
    </span>
    {@render connector()}
    <span class="nk-terminal-location">
      <span class="nk-terminal-symbol">
        <VaultPictogram kind={PictogramKind.Cloud} />
      </span>
      {vault.t(I18N_KEYS.FirstRunGuideMyCloud)}
    </span>
    {@render connector()}
    <span class="nk-terminal-location">
      <span
        class="nk-terminal-symbol"
        role="img"
        aria-label={vault.t(I18N_KEYS.FirstRunGuideDeviceSeries)}
      >
        <VaultPictogram kind={PictogramKind.Device} />
        <svg
          class="text-muted-foreground"
          width="calc(5 * var(--dot-pitch))"
          viewBox="0 0 15 3"
          fill="currentColor"
          aria-hidden="true"
        >
          <circle cx="1.5" cy="1.5" r="1.3" />
          <circle cx="7.5" cy="1.5" r="1.3" />
          <circle cx="13.5" cy="1.5" r="1.3" />
        </svg>
        <span class="text-dim"><VaultPictogram kind={PictogramKind.Device} /></span>
      </span>
      {vault.t(I18N_KEYS.FirstRunGuideAnotherDevice)}
    </span>
  </figure>
</section>
