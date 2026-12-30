<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { onMount, tick } from 'svelte'
  import {
    ArrowRight,
    Check,
    ChevronDown,
    Info,
    Search,
    Vault,
    KeyRound,
  } from '@lucide/svelte'
  import type { NookAppLocale } from '$app-wasm'
  import { ReleaseMessages } from '$lib/app/release-messages'
  import type { CatalogTranslationRequest } from '$lib/vault/translation'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  import {
    DeviceCheckPhase,
    StorageObservationStatus,
    simpleReleaseArchive,
    type DeviceCheck,
    type CompatibilityGroup,
  } from '$lib/app/release-archive'
  import ReleaseGuide from './ReleaseGuide.svelte'
  import { ColorMode } from '$lib/app/theme'
  import { ApplicationPath } from '$lib/runtime/routes'
  import NookLogo from '$lib/components/NookLogo.svelte'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import RunningBuild from './RunningBuild.svelte'
  import LocalStorageVersions from './LocalStorageVersions.svelte'
  import HeaderLanguageSelect from '$lib/components/HeaderLanguageSelect.svelte'
  import AppHeaderFrame from './AppHeaderFrame.svelte'

  let {
    embedded = false,
    panel,
    colorMode = document.documentElement.classList.contains(ColorMode.Dark)
      ? ColorMode.Dark
      : ColorMode.Light,
  }: { embedded?: boolean; panel?: { locale: NookAppLocale; close: () => void; shellBack?: boolean }; colorMode?: ColorMode } = $props()
  let locale = $state<NookAppLocale>(simpleReleaseArchive.locale)
  let listing = $state.raw(simpleReleaseArchive.load())
  const kinds = simpleReleaseArchive.kinds
  const build = simpleReleaseArchive.model().build
  const compatibilityKinds = simpleReleaseArchive.compatibilityKinds
  let check = $state.raw<DeviceCheck>({ phase: DeviceCheckPhase.Idle })
  const selectedGroup = $derived(
    check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[check.selection],
  )
  const compatibilityRows = $derived(
    new Map(
      selectedGroup ? selectedGroup.releases.map((row) => [row.tag, row]) : [],
    ),
  )
  const formatLabel = (format: CompatibilityGroup['format']) =>
    format === compatibilityKinds.baseline
      ? K.CompatibilityBaseline
      : K.CompatibilityIsolated
  const compatibilityLabels = new Map<
    CompatibilityGroup['releases'][number]['status'],
    I18nKey
  >([
    [compatibilityKinds.migration, K.CompatibilityMigration],
    [compatibilityKinds.incompatible, K.CompatibilityIncompatible],
    [compatibilityKinds.unknown, K.CompatibilityUnknown],
  ])
  async function checkDevice() {
    if (check.phase === DeviceCheckPhase.Checking) return
    const snapshot = listing
    check = { phase: DeviceCheckPhase.Checking }
    try {
      const report = await simpleReleaseArchive.inspect(snapshot)
      if (snapshot === listing)
        check = { phase: DeviceCheckPhase.Complete, report, selection: 0 }
    } catch {
      if (snapshot === listing) check = { phase: DeviceCheckPhase.Unavailable }
    }
  }
  function selectCopy(selection: number) {
    if (
      check.phase === DeviceCheckPhase.Complete &&
      check.report.groups[selection]
    )
      check = { ...check, selection }
  }
  function retryCatalog() {
    check = { phase: DeviceCheckPhase.Idle }
    listing = simpleReleaseArchive.load()
  }
  const pageSize = 30
  let allVersions = $state(false)
  let query = $state('')
  let limit = $state(pageSize)
  let heading: HTMLHeadingElement
  const activeLocale = $derived(panel ? panel.locale : locale)
  const t = $derived(new ReleaseMessages(activeLocale).translate)
  const returnHref = ApplicationPath.current.link(
    simpleReleaseArchive.unifiedDevelopment ? '/app/' : '/',
  )
  function close() {
    if (panel) panel.close()
    else if (embedded) window.history.back()
    else window.location.assign(returnHref)
  }
  function switchLanguage(value: NookAppLocale) {
    locale = value
    window.history.replaceState(
      window.history.state,
      '',
      simpleReleaseArchive.localizedHref(locale),
    )
    return true
  }
  onMount(() => {
    if (panel) {
      heading.focus()
      return
    }
    const previousTitle = document.title
    const previousLanguage = document.documentElement.lang
    const focusOptions: FocusOptions = { preventScroll: true }
    heading.focus(focusOptions)
    return () => {
      document.title = previousTitle
      document.documentElement.lang = previousLanguage
      if (embedded)
        void tick().then(() => simpleReleaseArchive.focusEntry())
    }
  })
  $effect(() => {
    if (panel) return
    document.title = t(K.ReleaseCatalogTitle)
    document.documentElement.lang = locale
  })
</script>

{#snippet catalog()}
    <div class="mb-4 flex items-center gap-3">
      {#if !panel?.shellBack}
        <BackButton
          label={t(K.ReleaseCatalogBack)}
          testId="release-return"
          onBack={close}
        />
      {/if}
      <h1
        bind:this={heading}
        tabindex="-1"
        class="text-2xl font-semibold tracking-tight outline-none"
      >
        {t(K.ReleaseCatalogChooser)}
      </h1>
    </div>
    <ReleaseGuide {t} />
    <RunningBuild {build} {t} />
    <LocalStorageVersions
      oncheck={checkDevice}
      {check}
      onbrowse={() => {
        check = { phase: DeviceCheckPhase.Idle }
        document.getElementById('check-device-formats')?.focus()
      }}
      onselect={selectCopy}
      {t}
    />
    <section aria-label={t(K.ReleaseCatalogAvailable)}>
      {#await listing}
        <p role="status" class="py-3 text-sm">{t(K.ReleaseCatalogLoading)}</p>
      {:then model}
        {#if model.catalog.kind === kinds.unavailable}
          <div
            role="status"
            class="flex flex-wrap items-center justify-between gap-2 border-y border-border py-2"
          >
            <p class="text-sm">{t(K.ReleaseCatalogUnavailable)}</p>
            <Button
              variant="text-action"
              class="px-2"
              onclick={retryCatalog}>{t(K.ReleaseCatalogRetry)}</Button
            >
          </div>
        {:else if model.catalog.releases.length === 0}
          <p class="py-3 text-sm text-muted-foreground">
            {t(K.ReleaseCatalogEmpty)}
          </p>
        {:else}
          {@const complete = model.catalog.releases}
          {@const milestones = model.catalog.milestones}
          {@const matching = allVersions
            ? complete.filter((release) =>
                release.tag.toLowerCase().includes(query.trim().toLowerCase()),
              )
            : milestones}
          {#if complete.length > milestones.length}
            {@const archiveCount: CatalogTranslationRequest = {
              key: K.ReleaseCatalogArchiveCount,
              replacements: { count: String(complete.length) },
            }}
            <div class="flex items-center justify-between gap-2">
              <h2 class="text-sm font-semibold">
                {t(
                  allVersions
                    ? K.ReleaseCatalogArchive
                    : K.ReleaseCatalogMilestones,
                )}
              </h2>
              <Button
                variant="plain"
                aria-expanded={allVersions}
                aria-controls="release-index"
                class="inline-flex min-h-11 items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                onclick={() => {
                  allVersions = !allVersions
                  query = ''
                  limit = pageSize
                }}
              >
                {allVersions
                  ? t(K.ReleaseCatalogMilestones)
                  : t(archiveCount)}
                <ChevronDown
                  class={allVersions ? 'size-3.5 rotate-180' : 'size-3.5'}
                  aria-hidden="true"
                />
              </Button>
            </div>
          {/if}
          <div id="release-index">
            {#if allVersions}
              <Label
                variant="plain"
                class="mb-2 flex min-h-11 items-center gap-2 border border-border bg-card px-3 text-muted-foreground focus-within:ring-2 focus-within:ring-ring"
              >
                <Search class="size-4 shrink-0" aria-hidden="true" />
                <Input
                  variant="plain"
                  type="search"
                  aria-label={t(K.ReleaseCatalogSearch)}
                  placeholder={t(K.ReleaseCatalogSearch)}
                  class="min-h-11 min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none"
                  bind:value={query}
                  oninput={() => (limit = pageSize)}
                />
              </Label>
            {/if}
            {#if matching.length === 0}
              <p
                role="status"
                class="border-t border-border py-3 text-sm text-muted-foreground"
              >
                {t(K.ReleaseCatalogNoMatches)}
              </p>
            {:else}
              <ul class="grid gap-2">
                {#each allVersions ? matching.slice(0, limit) : matching as release (release.tag)}
                  {@const compatibility = compatibilityRows.get(release.tag)}
                  {@const sourceLabel: CatalogTranslationRequest = {
                    key: K.ReleaseCatalogSourceForTag,
                    replacements: { tag: release.tag },
                  }}
                  {@const migrationSummary: CatalogTranslationRequest | false = release.migration.kind === kinds.boundary && {
                    key: K.ReleaseCatalogMigrationSummary,
                    replacements: {
                      from: t(formatLabel(release.migration.from)),
                      to: t(formatLabel(release.migration.to)),
                    },
                  }}
                  {@const compatibilityId = compatibility
                    ? 'compatibility-' + release.tag
                    : ''}
                  {@const statusId =
                    release.baseline || release.latest
                      ? 'status-' + release.tag
                      : ''}
                  {@const formatId =
                    release.migration.kind === kinds.boundary && !compatibility
                      ? 'format-' + release.tag
                      : ''}
                  <li class="relative rounded-lg border border-border bg-card">
                    <div class="release-head">
                      <div class="release-identity">
                        <strong
                          class="min-w-0 break-all text-lg font-semibold leading-tight tabular-nums"
                          >{release.tag}</strong
                        >
                        {#if release.latest || release.baseline || release.active}
                          <div
                            {...statusId ? { id: statusId } : {}}
                            class="release-badges"
                          >
                            {#if release.active}
                              <span
                                ><Check
                                  class="size-3.5"
                                  aria-hidden="true"
                                />{t(K.ReleaseCatalogCurrent)}</span
                              >
                            {/if}
                            {#if release.latest}<span
                                >{t(K.ReleaseCatalogLatest)}</span
                              >{/if}
                            {#if release.baseline}<span
                                >{t(K.ReleaseCatalogBaseline)}</span
                              >{/if}
                          </div>
                        {/if}
                      </div>
                      {#if !release.active && compatibility?.status !== compatibilityKinds.incompatible && !(selectedGroup && selectedGroup.state === compatibilityKinds.staged)}
                        <a
                          href={release.path}
                          referrerpolicy="no-referrer"
                          aria-describedby={[
                            statusId,
                            formatId,
                            compatibilityId,
                          ]
                            .filter(Boolean)
                            .join(' ')}
                          class="release-open"
                        >
                          {#if compatibility?.status === compatibilityKinds.migration}
                            {@const reviewLabel: CatalogTranslationRequest = {
                              key: K.CompatibilityReviewMigrationTag,
                              replacements: { tag: release.tag },
                            }}
                            <span aria-hidden="true">{t(K.CompatibilityReviewMigration)}</span>
                            <span class="sr-only">{t(reviewLabel)}</span>
                          {:else}
                            {@const openLabel: CatalogTranslationRequest = {
                              key: K.ReleaseCatalogOpenForTag,
                              replacements: { tag: release.tag },
                            }}
                            <span aria-hidden="true">{t(K.ReleaseCatalogOpen)}</span>
                            <span class="sr-only">{t(openLabel)}</span>
                          {/if}
                          <ArrowRight
                            class="size-4 shrink-0"
                            aria-hidden="true"
                          />
                        </a>
                      {/if}
                    </div>
                    {#snippet migrationNote()}
                      {#if compatibility && selectedGroup}
                        <span
                          id={compatibilityId}
                          class="block border-t border-border px-3 py-2.5 text-sm"
                        >
                          {#if compatibility.status === compatibilityKinds.direct}
                            <span
                              aria-hidden="true"
                              class="inline-flex items-center gap-1.5 font-medium"
                            >
                              <Check class="size-4" />{t(
                                K.CompatibilityGuideLatestDirect,
                              )}
                            </span>
                            <span class="sr-only"
                              >{t(
                                simpleReleaseArchive.directLabel(
                                  selectedGroup.contents,
                                ),
                              )}</span
                            >
                          {:else}
                            <span class="block font-medium"
                              >{t(
                                compatibilityLabels.get(compatibility.status) ||
                                  K.CompatibilityUnknown,
                              )}</span
                            >
                          {/if}
                          <span class="mt-1.5 flex flex-wrap gap-1.5 text-xs">
                            {#if selectedGroup.vaultStorage.status === StorageObservationStatus.Observed}
                              {@const upgrade: CatalogTranslationRequest | false = 'version' in compatibility.migrationTarget && {
                                key: K.ReleaseCatalogVersionUpgrade,
                                replacements: {
                                  version: selectedGroup.vaultStorage.version,
                                  target: compatibility.migrationTarget.version,
                                },
                              }}
                              {@const version = upgrade ? t(upgrade) : selectedGroup.vaultStorage.version}
                              {@const schema: CatalogTranslationRequest = {
                                key: K.ReleaseCatalogObservedVersion,
                                replacements: { label: t(K.ReleaseCatalogVaultSchema), version },
                              }}
                              {@const writer: CatalogTranslationRequest = {
                                key: K.ReleaseCatalogObservedVersion,
                                replacements: { label: t(K.ReleaseCatalogWriterVault), version },
                              }}
                              <span class="format-fact">
                                <Vault aria-hidden="true" class="size-3.5 shrink-0" />
                                <span class="sr-only">{t(schema)}</span>
                                <span aria-hidden="true">{t(writer)}</span>
                              </span>
                            {:else if 'version' in compatibility.migrationTarget}
                              {@const targetSchema: CatalogTranslationRequest = {
                                key: K.CompatibilityTargetSchemaVersion,
                                replacements: { version: compatibility.migrationTarget.version },
                              }}
                              <span class="format-fact"
                                ><Vault
                                  aria-hidden="true"
                                  class="size-3.5 shrink-0"
                                /><span
                                  >{t(targetSchema)}</span
                                ></span
                              >
                            {/if}
                            {#if selectedGroup.keyringStorage.status === StorageObservationStatus.Observed}
                              {@const version = selectedGroup.keyringStorage.version}
                              {@const schema: CatalogTranslationRequest = {
                                key: K.ReleaseCatalogObservedVersion,
                                replacements: { label: t(K.ReleaseCatalogKeyringSchema), version },
                              }}
                              {@const writer: CatalogTranslationRequest = {
                                key: K.ReleaseCatalogObservedVersion,
                                replacements: { label: t(K.ReleaseCatalogWriterKeyring), version },
                              }}
                              <span class="format-fact"
                                ><KeyRound
                                  aria-hidden="true"
                                  class="size-3.5 shrink-0"
                                /><span class="sr-only">{t(schema)}</span>
                                <span aria-hidden="true">{t(writer)}</span></span
                              >
                            {:else if selectedGroup.keyringStorage.status === StorageObservationStatus.Unsupported}
                              {@const envelope: CatalogTranslationRequest = {
                                key: K.ReleaseCatalogEnvelopeWithVersion,
                                replacements: { version: String(selectedGroup.keyringStorage.envelopeVersion) },
                              }}
                              <span class="format-fact"
                                ><KeyRound
                                  aria-hidden="true"
                                  class="size-3.5 shrink-0"
                                /><span
                                  >{t(envelope)}</span
                                ></span
                              >
                            {/if}
                          </span>
                        </span>
                      {/if}
                      {#if migrationSummary && !compatibility}
                        <span
                          id={formatId}
                          class="block border-t border-border px-3 py-2 text-sm text-muted-foreground"
                        >
                          {t(migrationSummary)}
                        </span>
                      {/if}
                    {/snippet}
                    {@render migrationNote()}
                    <details class="group">
                      <summary
                        aria-label={t(sourceLabel)}
                        class="absolute right-1 top-1 flex min-h-11 w-11 cursor-pointer list-none items-center justify-center text-muted-foreground rounded-md group-open:bg-muted group-open:text-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
                      >
                        <Info class="size-4" aria-hidden="true" />
                      </summary>
                      <div
                        class="border-t border-border bg-muted/40 px-3 py-2.5 text-xs text-muted-foreground"
                      >
                        {#if migrationSummary && compatibility}
                          <p class="mb-2">
                            {t(migrationSummary)}
                          </p>
                        {/if}
                        {t(K.ReleaseCatalogSource)}
                        <code
                          class="mt-1 block select-all break-all text-foreground"
                          >{release.commit}</code
                        >
                      </div>
                    </details>
                  </li>
                {/each}
              </ul>
              {#if allVersions && matching.length > limit}
                <Button
                  variant="text-action"
                  onclick={() => (limit += pageSize)}
                  >{t(K.ReleaseCatalogMore)}</Button
                >
              {/if}
            {/if}
          </div>
        {/if}
      {/await}
    </section>
{/snippet}

{#if panel}
  <section class="min-w-0" data-testid="dashboard-release-panel" aria-label={t(K.ReleaseCatalogChooser)}>
    {@render catalog()}
  </section>
{:else}
<div
  class="nk-stage min-h-svh bg-background text-foreground"
  class:dark={colorMode === ColorMode.Dark}
  data-testid="simple-releases"
>
  <AppHeaderFrame shellWidth="max-w-6xl">
    <a
      href={returnHref}
      class="flex min-h-11 items-center gap-2.5 font-semibold tracking-tight focus-visible:ring-2 focus-visible:ring-ring"
      aria-label={t(K.ReleaseCatalogBack)}
      onclick={(event) => {
        if (
          embedded &&
          !event.metaKey &&
          !event.ctrlKey &&
          !event.shiftKey &&
          !event.altKey
        ) {
          event.preventDefault()
          close()
        }
      }}
    >
      <NookLogo alt="" /> Nook
    </a>
    <HeaderLanguageSelect
      {locale}
      label={t(K.SettingsSelectLanguage)}
      onselect={switchLanguage}
    />
  </AppHeaderFrame>
  <main class="mx-auto w-full max-w-xl px-4 pt-5 pb-10 sm:px-6 sm:pt-8">
    {@render catalog()}
  </main>
</div>
{/if}

<style>
  .release-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    min-height: 3.25rem;
    padding: 0.25rem 3.125rem 0.25rem 0.75rem;
  }
  .release-open {
    display: inline-flex;
    min-height: 2.75rem;
    align-items: center;
    gap: 0.375rem;
    padding-inline: 0.5rem;
    border-radius: 0.375rem;
    font-size: 0.875rem;
    font-weight: 600;
    border: 1px solid var(--border);
    background: var(--secondary);
    max-width: 100%;
    overflow-wrap: anywhere;
  }
  .release-open:hover {
    background: var(--accent);
  }
  .release-open:focus-visible {
    outline: 2px solid var(--ring);
  }
  .release-identity {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.375rem;
  }
  .release-badges {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }
  .release-badges span {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    border-radius: 0.25rem;
    background: var(--muted);
    color: var(--muted-foreground);
    padding: 0.15rem 0.4rem;
    font-size: 0.75rem;
    line-height: 1.2;
  }
  .format-fact {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    border-radius: 0.3rem;
    background: var(--muted);
    padding: 0.25rem 0.45rem;
    font-variant-numeric: tabular-nums;
  }
  @media (max-width: 28rem) {
    .release-head {
      justify-content: flex-start;
      padding-block: 0.5rem;
    }
  }
</style>
