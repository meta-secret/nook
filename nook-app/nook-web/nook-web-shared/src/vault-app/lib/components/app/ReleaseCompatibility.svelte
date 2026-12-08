<script lang="ts">
  import { ArrowUpRight } from '@lucide/svelte'
  import {
    DeviceCheckPhase,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    onbrowse,
    t,
  }: {
    check: DeviceCheck
    onbrowse: () => void
    t: (key: I18nKey) => string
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
    {t(formatLabel(selectedGroup))}. {t(stateLabel(selectedGroup))}. {t(
      contentsLabel(selectedGroup),
    )}.
  {/if}
</span>
{#if selectedGroup}
  <div class="border-t border-border py-3 text-sm">
    <h3 class="font-semibold">{t(K.CompatibilityGuideLatest)}</h3>
    {#if 'release' in selectedGroup.guidance.latest}
      {@const latest = selectedGroup.guidance.latest.release}
      <p class="mt-1 text-sm">
        <strong>{latest.tag}</strong>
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
    <h3 class="mt-3 font-semibold">{t(K.CompatibilityGuideReader)}</h3>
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
  </div>
{/if}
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
