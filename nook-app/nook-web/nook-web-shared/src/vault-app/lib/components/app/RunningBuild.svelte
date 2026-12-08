<script lang="ts">
  import {
    simple_vault_schema,
    simple_keyring_schema,
    simple_release_capabilities,
  } from '$app-wasm'
  import NookIcon from '$web-shared/components/NookIcon.svelte'
  import { ColorMode } from '$lib/app/theme'
  import { ApplicationPath } from '$lib/runtime/routes'
  import { ChevronDown, KeyRound, Vault } from '@lucide/svelte'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let {
    build,
    colorMode,
    t,
  }: {
    colorMode: ColorMode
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
  class="mb-5 rounded-lg border border-border bg-card"
>
  <div class="summary">
    <div class="flex items-center gap-3">
      <NookIcon
        src={ApplicationPath.current.link(colorMode === ColorMode.Dark ? '/nook-logo-dark-transparent.png' : '/nook-logo-light.png')}
        alt=""
        class="size-14 shrink-0 object-contain"
      />
      <div class="min-w-0">
        <h2 id="running-build" class="text-sm font-medium text-muted-foreground">
          {t(K.ReleaseCatalogRunningApp)}
        </h2>
        <p
          class="mt-1 min-w-0 text-3xl font-semibold leading-tight tracking-tight [overflow-wrap:anywhere]"
        >
          Nook <span data-testid="release-running-build" class="tabular-nums"
            >{appVersion || t(K.ReleaseCatalogVersionUnavailable)}</span
          >
        </p>
      </div>
    </div>
    <div>
      <h3 id="writer-schemas" class="text-sm font-semibold">
        {t(K.ReleaseCatalogWriterSchemas)}
      </h3>
      <dl aria-labelledby="writer-schemas" class="schemas mt-2 text-sm">
        <div>
          <dt><Vault aria-hidden="true" class="size-4 shrink-0" />{t(K.ReleaseCatalogWriterVault)}</dt>
          <dd data-testid="release-running-schema">{targetSchema.version}</dd>
        </div>
        <div>
          <dt><KeyRound aria-hidden="true" class="size-4 shrink-0" />{t(K.ReleaseCatalogWriterKeyring)}</dt>
          <dd data-testid="release-running-keyring-schema">
            {keyringSchema.version}
          </dd>
        </div>
      </dl>
    </div>
  </div>
  <details class="group rounded-b-lg border-t border-border bg-muted/30 px-4">
    <summary
      class="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 text-sm font-medium hover:underline focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
    >
      {t(K.ReleaseCatalogBuildDetails)}
      <ChevronDown
        class="size-4 shrink-0 text-muted-foreground group-open:rotate-180"
        aria-hidden="true"
      />
    </summary>
    <dl class="metadata pb-3 text-sm">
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
  .summary {
    display: grid;
    gap: 1.25rem;
    padding: 1.25rem 1rem 1rem;
  }
  .schemas {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.375rem 0.5rem;
  }
  .schemas > div {
    display: grid;
    grid-row: span 2;
    grid-template-rows: subgrid;
    min-width: 0;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.375rem;
  }
  .schemas dt {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    line-height: 1.25;
  }
  .schemas dd {
    font-size: 1.375rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }
  .metadata {
    display: grid;
    column-gap: 1rem;
  }
  .metadata {
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  }
  @media (min-width: 36rem) {
    .metadata {
      grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
    }
  }
  .metadata > div {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: subgrid;
    align-items: baseline;
  }
  .metadata > div {
    border-top: 1px solid var(--border);
    padding-block: 0.5rem;
  }
  .metadata dd {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .metadata code {
    font-size: 0.8125rem;
  }
  dt {
    color: var(--color-muted-foreground);
  }
</style>
