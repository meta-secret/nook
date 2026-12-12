<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { ArrowUpRight } from '@lucide/svelte'
  import {
    DeviceCheckPhase,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import type { CatalogTranslationRequest } from '$lib/vault/translation'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    onbrowse,
    t,
  }: {
    check: DeviceCheck
    onbrowse: () => void
    t: (request: CatalogTranslationRequest) => string
  } = $props()
  const kinds = simpleReleaseArchive.compatibilityKinds
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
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

<span aria-live="polite" aria-atomic="true" class="sr-only">
  {#if selectedGroup}
    {@const summary: CatalogTranslationRequest = {
      key: K.CompatibilitySummary,
      replacements: {
        format: t(formatLabel(selectedGroup)),
        state: t(stateLabel(selectedGroup)),
        contents: t(contentsLabel(selectedGroup)),
      },
    }}
    {t(summary)}
  {/if}
</span>
{#if selectedGroup}
  <div
    class="mt-4 border-t border-border pt-3 text-sm"
    data-testid="device-format-result"
  >
    {#if 'release' in selectedGroup.guidance.latest}
      {@const latest = selectedGroup.guidance.latest.release}
      {@const latestLabel: CatalogTranslationRequest = {
        key: K.CompatibilityGuideLatestTag,
        replacements: { tag: latest.tag },
      }}
      <p class="mt-1 text-sm">
        <strong>{t(latestLabel)}</strong><br />
        {t(
          latest.status === kinds.direct
            ? simpleReleaseArchive.directLabel(selectedGroup.contents)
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
    <div class="mt-2 flex flex-wrap items-center justify-between gap-x-3">
      {#if 'release' in selectedGroup.guidance.directReader}
        {@const reader = selectedGroup.guidance.directReader.release}
        {@const readerLabel: CatalogTranslationRequest = {
          key: K.CompatibilityGuideOpenTag,
          replacements: { tag: reader.tag },
        }}
        <a
          class="inline-flex min-h-11 items-center gap-1 text-sm font-semibold underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
          href={reader.path}
          data-testid="matching-reader"
        >
          {t(readerLabel)}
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
      <Button
        variant="plain"
        class="min-h-11 text-sm text-muted-foreground underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
        onclick={onbrowse}>{t(K.CompatibilityBrowse)}</Button
      >
    </div>
    {#if check.phase === DeviceCheckPhase.Complete}
      {@const report = check.report}
      {@const group = selectedGroup}
      {#if !report.inventoryComplete}<p role="status" class="mt-1 text-xs">
          {t(K.CompatibilityPartial)}
        </p>{/if}

      {#if group.state === kinds.staged && report.groups.some( (copy) => copy.releases.some((row) => row.baselineReader) )}
        <p class="mt-2 text-xs font-medium">
          {t(K.CompatibilityStagedRecovery)}
        </p>
      {/if}
    {/if}
  </div>
{:else if check.phase === DeviceCheckPhase.Unavailable}
  <p role="status" class="mt-3 text-sm">{t(K.CompatibilityUnavailable)}</p>
{:else if check.phase === DeviceCheckPhase.Complete}
  {@const report = check.report}
  <div data-testid="device-format-result" class="mt-3 text-sm">
    <p role="status">
      {t(
        report.inventoryComplete
          ? K.CompatibilityEmpty
          : K.CompatibilityUnavailable,
      )}
    </p>
  </div>
{/if}
