<script lang="ts">
  import { simple_vault_schema, simple_release_capabilities } from '$app-wasm'
  import { ChevronDown } from '@lucide/svelte'
  import {
    DeviceCheckPhase,
    simpleReleaseArchive,
    type CompatibilityGroup,
    type DeviceCheck,
  } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    build,
    check,
    oncheck,
    checkButton = $bindable(),
    t,
  }: {
    build: ReturnType<typeof simpleReleaseArchive.model>['build']
    check: DeviceCheck
    oncheck: () => void
    checkButton: HTMLButtonElement | undefined
    t: (key: I18nKey) => string
  } = $props()

  const targetSchema = simple_vault_schema()
  const capabilities = simple_release_capabilities()
  const kinds = simpleReleaseArchive.kinds
  const copyKinds = simpleReleaseArchive.compatibilityKinds
  const stateLabels = new Map<CompatibilityGroup['state'], I18nKey>([
    [copyKinds.active, K.CompatibilityActive],
    [copyKinds.retained, K.CompatibilityRetained],
    [copyKinds.staged, K.CompatibilityStaged],
  ])
  const buildKind = $derived(
    build.kind === kinds.tagged
      ? K.ReleaseCatalogPublished
      : build.kind === kinds.preview
        ? K.ReleaseCatalogPreview
        : build.kind === kinds.development
          ? K.ReleaseCatalogDevelopment
          : K.ReleaseCatalogUnknown,
  )
  const unknown = $derived(
    check.phase === DeviceCheckPhase.Idle
      ? K.ReleaseCatalogNotChecked
      : check.phase === DeviceCheckPhase.Checking
        ? K.CompatibilityChecking
        : check.phase === DeviceCheckPhase.Complete &&
            check.report.inventoryComplete
          ? K.ReleaseCatalogNotFound
          : K.ReleaseCatalogUndetermined,
  )
</script>

<section
  aria-labelledby="running-build"
  class="mb-5 border-y border-border bg-card px-4"
>
  <h2 id="running-build" class="pt-4 text-lg font-semibold leading-tight">
    {t(K.ReleaseCatalogDeviceVersions)}
  </h2>
  <dl class="mt-1 divide-y divide-border text-sm">
    <div class="version-row">
      <dt>{t(K.ReleaseCatalogRunning)}</dt>
      <dd data-testid="release-running-build">
        {build.kind === kinds.tagged ? build.tag : t(buildKind)}
      </dd>
    </div>
    {#snippet schemas(vault: string, keyring: string)}
      <div class="version-row">
        <dt>{t(K.ReleaseCatalogVaultSchema)}</dt>
        <dd data-testid="release-vault-schema">{vault}</dd>
      </div>
      <div class="version-row">
        <dt>{t(K.ReleaseCatalogKeyringSchema)}</dt>
        <dd data-testid="release-keyring-schema">{keyring}</dd>
      </div>
    {/snippet}
    {#if check.phase === DeviceCheckPhase.Complete && check.report.groups.length}
      {#each check.report.groups as group (group.format)}
        {#if check.report.groups.length > 1 || group.state !== copyKinds.active}
          <div class="version-row">
            <dt>{t(K.CompatibilityChooseCopy)}</dt>
            <dd>
              {t(
                group.format === copyKinds.baseline
                  ? K.CompatibilityBaseline
                  : K.CompatibilityIsolated,
              )} · {t(
                stateLabels.get(group.state) ?? K.CompatibilityUnconfirmed,
              )}
            </dd>
          </div>
        {/if}
        {@render schemas(
          group.vaultSchemaVersion ??
            t(
              group.contents === copyKinds.keyring
                ? K.ReleaseCatalogNotFound
                : K.ReleaseCatalogUndetermined,
            ),
          group.keyringSchemaVersion?.toString() ??
            t(
              group.keyring === 'absent'
                ? K.ReleaseCatalogNotFound
                : K.ReleaseCatalogUndetermined,
            ),
        )}
      {/each}
    {:else}
      {@render schemas(t(unknown), t(unknown))}
    {/if}
  </dl>
  <div
    class="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border py-2"
  >
    <button
      type="button"
      bind:this={checkButton}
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
  <details class="group border-t border-border">
    <summary
      class="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 text-sm font-medium hover:underline focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
    >
      {t(K.ReleaseCatalogBuildDetails)}
      <ChevronDown
        class="size-4 shrink-0 text-muted-foreground group-open:rotate-180"
        aria-hidden="true"
      />
    </summary>
    <dl class="space-y-2 pb-3 text-xs">
      <div>
        <dt>{t(K.ReleaseCatalogBuildType)}</dt>
        <dd>{t(buildKind)}</dd>
      </div>
      <div>
        <dt>{t(K.ReleaseCatalogBuildVaultFormat)}</dt>
        <dd>
          {targetSchema.version} · {t(
            targetSchema.format === copyKinds.baseline
              ? K.CompatibilityBaseline
              : K.CompatibilityIsolated,
          )}
        </dd>
      </div>
      <div>
        <dt>{t(K.ReleaseCatalogReaderProfile)}</dt>
        <dd class="break-all font-mono">{capabilities.readerProfile}</dd>
      </div>
      {#if build.kind === kinds.preview}
        <div>
          <dt>{t(K.ReleaseCatalogPreviewId)}</dt>
          <dd class="break-all font-mono">{build.preview}</dd>
        </div>
      {/if}
      {#if build.kind !== kinds.unknown}<div>
          <dt>{t(K.ReleaseCatalogSource)}</dt>
          <dd><code class="select-all break-all">{build.commit}</code></dd>
        </div>{/if}
    </dl>
  </details>
</section>

<style>
  .version-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    align-items: baseline;
    gap: 0.75rem;
    padding-block: 0.65rem;
  }
  dt {
    color: var(--color-muted-foreground);
  }
  .version-row dd {
    font-weight: 600;
    overflow-wrap: anywhere;
    font-variant-numeric: tabular-nums;
  }
</style>
