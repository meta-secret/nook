<script lang="ts">
  import { ArrowUpRight, Tag, Vault } from '@lucide/svelte'
  import {
    DeviceCheckPhase,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    listing,
    oncheck,
    onbrowse,
    onselect,
    t,
  }: {
    check: DeviceCheck
    listing: ReturnType<typeof simpleReleaseArchive.load>
    oncheck: () => void
    onbrowse: () => void
    onselect: (selection: number) => void
    t: (key: I18nKey) => string
  } = $props()
  const kinds = simpleReleaseArchive.compatibilityKinds
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
  )
  const reportKinds = simpleReleaseArchive.kinds
  const showUpgrade = $derived(
    selectedGroup &&
      'release' in selectedGroup.guidance.latest &&
      selectedGroup.guidance.latest.release.status === kinds.migration &&
      'version' in selectedGroup.vaultStorage,
  )
  const formatLabel = (group: CompatibilityGroup) =>
    group.format === kinds.baseline
      ? K.CompatibilityBaseline
      : K.CompatibilityIsolated
  const stateLabels = new Map<CompatibilityGroup['state'], I18nKey>([
    [kinds.active, K.CompatibilityActive],
    [kinds.retained, K.CompatibilityRetained],
    [kinds.staged, K.CompatibilityStaged],
  ])
  const contentsLabels = new Map<CompatibilityGroup['contents'], I18nKey>([
    [kinds.vault, K.CompatibilityVault],
    [kinds.keyring, K.CompatibilityKeyring],
    [kinds.vaultAndKeyring, K.CompatibilityBoth],
  ])
  const stateLabel = (group: CompatibilityGroup) =>
    stateLabels.get(group.state) || K.CompatibilityUnconfirmed
  const contentsLabel = (group: CompatibilityGroup) =>
    group.keyringStorage.status === 'unversioned'
      ? K.ReleaseCatalogKeyringUnversioned
      : contentsLabels.get(group.contents) || K.CompatibilityUnknownRecords
</script>

<section
  aria-labelledby="compatibility-heading"
  class="mb-5 border border-border bg-card"
>
  <div class="px-4">
    <span aria-live="polite" aria-atomic="true" class="sr-only">
      {#if selectedGroup}
        {t(formatLabel(selectedGroup))}. {t(stateLabel(selectedGroup))}. {t(
          contentsLabel(selectedGroup),
        )}.
      {/if}
    </span>
    <div class="py-3">
      <h2 id="compatibility-heading" class="text-base font-semibold">
        {t(K.CompatibilityTitle)}
      </h2>
      <div class="mt-3 border-l-2 border-border pl-3">
        <h3 class="flex items-center gap-1.5 text-sm font-semibold">
          <Tag class="size-4" aria-hidden="true" />
          {t(K.CompatibilityGuideLatest)}
        </h3>
        {#if selectedGroup}
          {#if 'release' in selectedGroup.guidance.latest}
            {@const latest = selectedGroup.guidance.latest.release}
            <p class="mt-1 text-sm">
              <strong>{latest.tag}</strong>
              {t(
                latest.status === kinds.direct
                  ? K.CompatibilityGuideLatestDirect
                  : latest.status === kinds.migration
                    ? K.CompatibilityMigration
                    : latest.status === kinds.incompatible
                      ? K.CompatibilityIncompatible
                      : K.CompatibilityUnknown,
              )}
            </p>
          {:else}
            <p class="text-sm">{t(K.CompatibilityGuideLatestUnavailable)}</p>
          {/if}
        {:else}
          {#await listing}
            <p class="text-sm">{t(K.ReleaseCatalogLoading)}</p>
          {:then model}
            {@const latest =
              model.catalog.kind === reportKinds.available &&
              model.catalog.releases.find((entry) => entry.latest)}
            <p class="text-sm font-semibold">
              {latest ? latest.tag : t(K.CompatibilityGuideLatestUnavailable)}
            </p>
          {/await}
        {/if}
      </div>
      {#if check.phase === DeviceCheckPhase.Complete && check.report.groups.length > 1}
        <fieldset>
          <legend class="text-xs font-medium text-muted-foreground"
            >{t(K.CompatibilityChooseCopy)}</legend
          >
          <div class="mt-1 flex flex-wrap gap-1">
            {#each check.report.groups as item, index (item.format)}
              <label
                class="inline-flex min-h-11 cursor-pointer items-center gap-2 border border-border px-2.5 text-sm has-checked:bg-secondary has-focus-visible:outline-2 has-focus-visible:outline-ring"
              >
                <input
                  type="radio"
                  name="local-generation"
                  class="accent-primary"
                  checked={index === check.selection}
                  onchange={() => onselect(index)}
                />
                <span
                  >{t(formatLabel(item))}
                  <span class="text-xs text-muted-foreground"
                    >· {t(stateLabel(item))}</span
                  ></span
                >
              </label>
            {/each}
          </div>
        </fieldset>
      {/if}
      <div class="mt-3 border-l-2 border-primary pl-3">
        <h3 class="flex flex-wrap items-center gap-1.5 text-sm font-semibold">
          <Vault class="size-4" aria-hidden="true" />
          {t(K.CompatibilityGuideReader)}
        </h3>
        {#if selectedGroup && 'version' in selectedGroup.vaultStorage}
          <p class="mt-1 text-xs text-muted-foreground">
            {t(K.ReleaseCatalogVaultSchema)}
            {selectedGroup.vaultStorage.version}
          </p>
        {/if}
        {#if selectedGroup && 'version' in selectedGroup.keyringStorage}
          <p class="text-xs text-muted-foreground">
            {t(K.ReleaseCatalogKeyringSchema)}
            {selectedGroup.keyringStorage.version}
          </p>
        {/if}
        {#if selectedGroup}
          {#if 'release' in selectedGroup.guidance.directReader}
            {@const reader = selectedGroup.guidance.directReader.release}
            <a
              class="inline-flex min-h-11 items-center gap-1 text-sm font-semibold underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
              href={reader.path}
              data-testid="matching-reader"
            >
              {t(K.CompatibilityGuideOpen)}
              {reader.tag}
              <ArrowUpRight class="size-4" aria-hidden="true" />
            </a>
          {:else}
            <p class="text-sm">
              {t(
                check.phase === DeviceCheckPhase.Complete &&
                  !check.report.catalogAvailable
                  ? K.CompatibilityCatalogUnavailable
                  : K.CompatibilityGuideNoMatch,
              )}
            </p>
          {/if}
        {:else if check.phase === DeviceCheckPhase.Idle}
          <p class="text-sm">{t(K.CompatibilityGuideIdle)}</p>
        {:else if check.phase === DeviceCheckPhase.Checking}
          <p role="status" class="text-sm">{t(K.CompatibilityChecking)}</p>
        {/if}
      </div>
      {#if showUpgrade}
        <h3 class="mt-3 text-sm font-medium">
          {t(K.CompatibilityUpgradeHeading)}
        </h3>
        <svg
          role="img"
          aria-label={t(K.CompatibilityGuide)}
          viewBox="0 0 264 72"
          class="mt-2 block w-full max-w-80"
        >
          <g
            stroke="currentColor"
            stroke-width="1.5"
            fill="none"
            class="text-muted-foreground"
          >
            <path
              d="M85 36h10q5 0 5-5v-8q0-5 5-5h12m-4-4 4 4-4 4 M95 36q5 0 5 5v8q0 5 5 5h12m-4-4 4 4-4 4"
            />
          </g>
          <g fill="currentColor" font-size="13" font-weight="500">
            <text x="0" y="41">{t(K.CompatibilitySourceVault)}</text>
            <text x="126" y="23">{t(K.CompatibilityOriginalRetained)}</text>
            <text x="126" y="59">{t(K.CompatibilityUpgradedCopy)}</text>
          </g>
        </svg>
      {/if}
    </div>
    {#if check.phase === DeviceCheckPhase.Unavailable}
      <p role="status" class="pb-3 text-sm">{t(K.CompatibilityUnavailable)}</p>
    {:else if check.phase === DeviceCheckPhase.Complete}
      {@const { report, selection } = check}
      {@const group = report.groups[selection]}
      <div
        data-testid="device-format-result"
        class="border-t border-border py-3 text-sm"
      >
        {#if group}
          {#if !report.inventoryComplete}<p role="status" class="mt-1 text-xs">
              {t(K.CompatibilityPartial)}
            </p>{/if}

          {#if group.state === kinds.staged && report.groups.some( (copy) => copy.releases.some((row) => row.baselineReader) )}
            <p class="mt-2 text-xs font-medium">
              {t(K.CompatibilityStagedRecovery)}
            </p>
          {/if}
          <button
            type="button"
            class="flex min-h-11 items-center text-xs text-muted-foreground underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
            onclick={onbrowse}>{t(K.CompatibilityBrowse)}</button
          >
        {:else}
          <p role="status">
            {t(
              report.inventoryComplete
                ? K.CompatibilityEmpty
                : K.CompatibilityUnavailable,
            )}
          </p>
        {/if}
      </div>
    {/if}
    <div
      class="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border py-2"
    >
      <button
        type="button"
        id="check-device-formats"
        data-testid="check-device-formats"
        disabled={check.phase === DeviceCheckPhase.Checking}
        onclick={oncheck}
        class="min-h-11 shrink-0 border border-border px-3 text-sm font-semibold hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
      >
        {t(
          check.phase === DeviceCheckPhase.Idle
            ? K.CompatibilityCheck
            : check.phase === DeviceCheckPhase.Checking
              ? K.CompatibilityChecking
              : K.CompatibilityRecheck,
        )}
      </button>
      <p class="min-w-36 flex-1 text-xs text-muted-foreground">
        {t(K.CompatibilityLocal)}
      </p>
    </div>
  </div>
</section>
