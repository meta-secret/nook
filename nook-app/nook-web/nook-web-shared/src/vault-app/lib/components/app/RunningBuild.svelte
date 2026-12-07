<script lang="ts">
  import { simple_vault_schema, simple_release_capabilities } from '$app-wasm'
  import { ChevronDown } from '@lucide/svelte'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    build,
    t,
  }: {
    build: ReturnType<typeof simpleReleaseArchive.model>['build']
    t: (key: I18nKey) => string
  } = $props()
  const targetSchema = simple_vault_schema()
  const capabilities = simple_release_capabilities()
  const kinds = simpleReleaseArchive.kinds
  const copyKinds = simpleReleaseArchive.compatibilityKinds
  const fullVersion = $derived(
    build.kind === kinds.unknown ? undefined : build.version,
  )
  const appVersion = $derived(
    build.kind === kinds.tagged
      ? fullVersion
      : fullVersion?.replace(/[.+]git\.[a-f0-9]+$/, ''),
  )
</script>

<section
  aria-labelledby="running-build"
  class="mb-5 border-y border-border bg-card px-4"
>
  <h2 id="running-build" class="pt-4 text-lg font-semibold leading-tight">
    {t(K.ReleaseCatalogRunningApp)}
  </h2>
  <dl class="my-3 grid grid-cols-2 gap-x-4 text-sm">
    <div class="row-span-2 grid min-w-0 grid-rows-subgrid">
      <dt>{t(K.ReleaseCatalogRunning)}</dt>
      <dd
        data-testid="release-running-build"
        class="mt-1 text-lg font-semibold leading-tight tabular-nums [overflow-wrap:anywhere]"
      >
        {appVersion ?? t(K.ReleaseCatalogVersionUnavailable)}
      </dd>
    </div>
    <div class="row-span-2 grid min-w-0 grid-rows-subgrid">
      <dt>{t(K.ReleaseCatalogBuildVaultFormat)}</dt>
      <dd
        data-testid="release-running-schema"
        class="mt-1 text-lg font-semibold leading-tight tabular-nums"
      >
        {targetSchema.version}
      </dd>
    </div>
  </dl>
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
      {#if fullVersion && fullVersion !== appVersion}
        <div>
          <dt>{t(K.ReleaseCatalogFullBuildVersion)}</dt>
          <dd><code class="select-all break-all">{fullVersion}</code></dd>
        </div>
      {/if}
      <div>
        <dt>
          {t(
            build.kind === kinds.tagged
              ? K.ReleaseCatalogReleaseTag
              : K.ReleaseCatalogBuildChannel,
          )}
        </dt>
        <dd>
          {build.kind === kinds.tagged
            ? build.tag
            : t(
                build.kind === kinds.preview
                  ? K.ReleaseCatalogPreview
                  : build.kind === kinds.development
                    ? K.ReleaseCatalogDevelopment
                    : K.ReleaseCatalogUnknown,
              )}
        </dd>
      </div>
      <div>
        <dt>{t(K.ReleaseCatalogStorageLayout)}</dt>
        <dd>
          {t(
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
  dt {
    color: var(--color-muted-foreground);
  }
</style>
