<script lang="ts">
  import {
    ArrowRight,
    CheckCheck,
    Copy,
    Database,
    ShieldCheck,
  } from '@lucide/svelte'
  import {
    DeviceCheckPhase,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    check,
    oncheck,
    onbrowse,
    onselect,
    t,
  }: {
    check: DeviceCheck
    oncheck: () => void
    onbrowse: () => void
    onselect: (selection: number) => void
    t: (key: I18nKey) => string
  } = $props()
  let checkButton: HTMLButtonElement
  const kinds = simpleReleaseArchive.compatibilityKinds
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
  )
  const stages = [
    { icon: Copy, label: K.CompatibilityCopy },
    { icon: ShieldCheck, label: K.CompatibilityVerify },
    { icon: CheckCheck, label: K.CompatibilityActivate },
  ]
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
    contentsLabels.get(group.contents) || K.CompatibilityUnknownRecords
</script>

<section
  aria-labelledby="compatibility-heading"
  class="mb-5 border border-border bg-card"
>
  <div class="px-3 pt-3">
    <h2 id="compatibility-heading" class="text-sm font-semibold">
      {t(K.CompatibilityTitle)}
    </h2>
    <p class="mt-2 text-xs text-muted-foreground">
      {t(K.CompatibilityUpgrade)}
    </p>
    <div
      role="group"
      aria-label={t(K.CompatibilityUpgrade)}
      class="mt-1 grid grid-cols-[1fr_auto_1fr_auto_1fr] items-center border-y border-border bg-secondary"
    >
      {#each stages as stage, index (stage.label)}
        <span
          class="flex items-center justify-center gap-1.5 py-2 text-xs font-medium"
        >
          <stage.icon
            class="size-3.5 shrink-0 text-muted-foreground max-[360px]:hidden"
            aria-hidden="true"
          />
          {t(stage.label)}
        </span>
        {#if index < stages.length - 1}<ArrowRight
            class="size-3 text-muted-foreground"
            aria-hidden="true"
          />{/if}
      {/each}
    </div>
    <p class="mt-2 text-xs leading-relaxed text-muted-foreground">
      {t(K.CompatibilityRecovery)}
    </p>
  </div>
  <div class="mt-3 border-t border-border px-3">
    <span aria-live="polite" aria-atomic="true" class="sr-only">
      {#if selectedGroup}
        {t(formatLabel(selectedGroup))}. {t(stateLabel(selectedGroup))}. {t(
          contentsLabel(selectedGroup),
        )}.
      {/if}
    </span>
    <div class="flex flex-wrap items-center justify-between gap-x-3 py-1">
      <p
        class="min-w-[10rem] flex-1 text-xs leading-relaxed text-muted-foreground"
      >
        {t(K.CompatibilityLocal)}
      </p>
      <button
        type="button"
        data-testid="check-device-formats"
        bind:this={checkButton}
        class="inline-flex min-h-11 items-center gap-1.5 text-sm font-semibold hover:underline focus-visible:outline-2 focus-visible:outline-ring"
        disabled={check.phase === DeviceCheckPhase.Checking}
        onclick={oncheck}
      >
        <Database class="size-4 shrink-0" aria-hidden="true" />
        {t(
          check.phase === DeviceCheckPhase.Idle
            ? K.CompatibilityCheck
            : check.phase === DeviceCheckPhase.Checking
              ? K.CompatibilityChecking
              : K.CompatibilityRecheck,
        )}
      </button>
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
              {original.tag}<ArrowRight
                class="size-4 shrink-0"
                aria-hidden="true"
              />
            </a>
          {/if}
          <button
            type="button"
            class="flex min-h-11 items-center text-xs text-muted-foreground underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
            onclick={() => {
              onbrowse()
              checkButton.focus()
            }}>{t(K.CompatibilityBrowse)}</button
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
