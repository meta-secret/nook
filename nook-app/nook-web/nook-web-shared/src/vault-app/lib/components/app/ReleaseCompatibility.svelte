<script lang="ts">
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
    onselect,
    t,
  }: {
    check: DeviceCheck
    onbrowse: () => void
    onselect: (selection: number) => void
    t: (key: I18nKey) => string
  } = $props()
  const kinds = simpleReleaseArchive.compatibilityKinds
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
  )
  const showUpgrade = $derived(
    check.phase === DeviceCheckPhase.Idle || check.phase === DeviceCheckPhase.Checking || Boolean(selectedGroup),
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
        {t(showUpgrade ? K.CompatibilityUpgradeHeading : K.CompatibilityTitle)}
      </h2>
      {#if showUpgrade}
        <svg
          role="img"
          aria-label={t(K.CompatibilityGuide)}
          viewBox="0 0 264 72"
          class="mt-2 block w-full max-w-80"
        >
          <g stroke="currentColor" stroke-width="1.5" fill="none" class="text-muted-foreground">
            <path d="M85 36h10q5 0 5-5v-8q0-5 5-5h12m-4-4 4 4-4 4 M95 36q5 0 5 5v8q0 5 5 5h12m-4-4 4 4-4 4" />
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
          {#if report.groups.length > 1}
            <fieldset>
              <legend class="text-xs font-medium text-muted-foreground"
                >{t(K.CompatibilityChooseCopy)}</legend
              >
              <div class="mt-1 flex flex-wrap gap-1">
                {#each report.groups as item, index (item.format)}
                  <label
                    class="inline-flex min-h-11 cursor-pointer items-center gap-2 border border-border px-2.5 text-sm has-checked:bg-secondary has-focus-visible:outline-2 has-focus-visible:outline-ring"
                  >
                    <input
                      type="radio"
                      name="local-generation"
                      class="accent-primary"
                      checked={index === selection}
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
          {:else}
            <p class="font-semibold">
              {t(formatLabel(group))}
              <span class="font-normal text-muted-foreground"
                >· {t(stateLabel(group))}</span
              >
            </p>
          {/if}
          <p class="mt-1 text-xs text-muted-foreground">
            {t(contentsLabel(group))}. {t(K.CompatibilityFormatNote)}
          </p>
          {#if !report.inventoryComplete}<p role="status" class="mt-1 text-xs">
              {t(K.CompatibilityPartial)}
            </p>{/if}
          {#if !report.catalogAvailable}<p role="status" class="mt-1 text-xs">
              {t(K.CompatibilityCatalogUnavailable)}
            </p>{/if}
          {@const original = group.releases.find(
            (release) => release.baselineReader,
          )}
          {#if group.state === kinds.staged && report.groups.some( (copy) => copy.releases.some((row) => row.baselineReader) )}
            <p class="mt-2 text-xs font-medium">
              {t(K.CompatibilityStagedRecovery)}
            </p>
          {/if}
          {#if original}
            <a
              href={original.path}
              referrerpolicy="no-referrer"
              class="mt-1 inline-flex min-h-11 items-center gap-1.5 text-sm font-medium underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
            >
              {t(K.CompatibilityOriginal)}
              {original.tag}
            </a>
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
  </div>
</section>
