<script lang="ts">
  import {
    simple_vault_schema,
    simple_keyring_schema,
    simple_release_capabilities,
  } from '$app-wasm'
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
  const keyringSchema = simple_keyring_schema()
  const capabilities = simple_release_capabilities()
  const kinds = simpleReleaseArchive.kinds
  const fullVersion = $derived(
    'version' in build && 'full' in build.version ? build.version.full : '',
  )
  const appVersion = $derived(simpleReleaseArchive.displayVersion(build))
</script>

<section
  aria-labelledby="running-build"
  class="mb-5 border-y border-border bg-card px-4"
>
  <h2 id="running-build" class="pt-4 text-lg font-semibold leading-tight">
    {t(K.ReleaseCatalogRunningApp)}
  </h2>
  {#snippet version(label: I18nKey, value: string, testId: string)}
    <div
      class="grid grid-cols-subgrid col-span-2 items-baseline py-1.5 sm:col-span-1 sm:row-span-2 sm:grid-cols-1 sm:grid-rows-subgrid sm:py-0"
    >
      <dt>{t(label)}</dt>
      <dd
        data-testid={testId}
        class="min-w-0 text-base font-semibold leading-tight tabular-nums [overflow-wrap:anywhere] sm:mt-1 sm:text-lg"
      >
        {value}
      </dd>
    </div>
  {/snippet}
  <dl
    class="my-3 grid grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-x-4 text-sm sm:grid-cols-3"
  >
    {@render version(
      K.ReleaseCatalogRunning,
      appVersion || t(K.ReleaseCatalogVersionUnavailable),
      'release-running-build',
    )}
    {@render version(
      K.ReleaseCatalogBuildVaultFormat,
      targetSchema.version,
      'release-running-schema',
    )}
    {@render version(
      K.ReleaseCatalogBuildKeyringFormat,
      keyringSchema.version,
      'release-running-keyring-schema',
    )}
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
