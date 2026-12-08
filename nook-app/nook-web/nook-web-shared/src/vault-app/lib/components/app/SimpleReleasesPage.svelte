<script lang="ts">
  import { onMount, tick } from 'svelte'
  import {
    ArrowRight,
    Check,
    ChevronDown,
    Info,
    Search,
    Tag,
  } from '@lucide/svelte'
  import { translate_key, type NookAppLocale } from '$app-wasm'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  import {
    DeviceCheckPhase,
    StorageObservationStatus,
    simpleReleaseArchive,
    type DeviceCheck,
    type CompatibilityGroup,
  } from '$lib/app/release-archive'
  import ReleaseCompatibility from './ReleaseCompatibility.svelte'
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
    colorMode = document.documentElement.classList.contains(ColorMode.Dark)
      ? ColorMode.Dark
      : ColorMode.Light,
  }: { embedded?: boolean; colorMode?: ColorMode } = $props()
  let locale = $state<NookAppLocale>(simpleReleaseArchive.locale)
  let listing = $state.raw(simpleReleaseArchive.load())
  const kinds = simpleReleaseArchive.kinds
  const build = simpleReleaseArchive.model().build
  const brandVersion = simpleReleaseArchive.displayVersion(build)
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
  const directLabels = new Map<CompatibilityGroup['contents'], I18nKey>([
    [compatibilityKinds.vault, K.CompatibilityDirectVault],
    [compatibilityKinds.keyring, K.CompatibilityDirectKeyring],
    [compatibilityKinds.vaultAndKeyring, K.CompatibilityDirectBoth],
  ])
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
  const t = (key: I18nKey) => translate_key(locale, key)
  const returnHref = ApplicationPath.current.link(simpleReleaseArchive.unifiedDevelopment ? '/app/' : '/')
  function close() {
    if (embedded) window.history.back()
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
    const previousTitle = document.title
    const previousLanguage = document.documentElement.lang
    const focusOptions: FocusOptions = { preventScroll: true }
    heading.focus(focusOptions)
    return () => {
      document.title = previousTitle
      document.documentElement.lang = previousLanguage
      if (embedded)
        void tick().then(() =>
          document
            .querySelector<HTMLElement>('[data-testid="header-releases-link"]')
            ?.focus(),
        )
    }
  })
  $effect(() => {
    document.title = t(K.ReleaseCatalogTitle)
    document.documentElement.lang = locale
  })
</script>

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
      <NookLogo {colorMode} /> Nook
      {#if brandVersion}
        <span data-testid="header-build-version" class="max-w-32 break-all text-xs font-medium text-muted-foreground">v{brandVersion}</span>
      {/if}
    </a>
    <HeaderLanguageSelect
      {locale}
      label={t(K.SettingsSelectLanguage)}
      onselect={switchLanguage}
    />
  </AppHeaderFrame>
  <main class="mx-auto w-full max-w-xl px-4 pt-5 pb-10 sm:px-6 sm:pt-8">
    <div class="mb-4 flex items-center gap-3">
      <BackButton
        label={t(K.ReleaseCatalogBack)}
        testId="release-return"
        onBack={close}
      />
      <h1
        bind:this={heading}
        tabindex="-1"
        class="text-2xl font-semibold tracking-tight outline-none"
      >
        {t(K.ReleaseCatalogChooser)}
      </h1>
    </div>
    <ReleaseCompatibility
      {listing}
      oncheck={checkDevice}
      {check}
      onbrowse={() => {
        check = { phase: DeviceCheckPhase.Idle }
        document.getElementById('check-device-formats')?.focus()
      }}
      onselect={selectCopy}
      {t}
    />
    <RunningBuild {build} {t} />
    <LocalStorageVersions {check} {t} />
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
            <button
              type="button"
              class="min-h-11 px-2 text-sm font-medium underline underline-offset-4 focus-visible:ring-2 focus-visible:ring-ring"
              onclick={retryCatalog}>{t(K.ReleaseCatalogRetry)}</button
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
            <div class="flex items-center justify-between gap-2">
              <h2 class="text-sm font-semibold">
                {t(
                  allVersions
                    ? K.ReleaseCatalogArchive
                    : K.ReleaseCatalogMilestones,
                )}
              </h2>
              <button
                type="button"
                aria-expanded={allVersions}
                aria-controls="release-index"
                class="inline-flex min-h-11 items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                onclick={() => {
                  allVersions = !allVersions
                  query = ''
                  limit = pageSize
                }}
              >
                {#if allVersions}{t(K.ReleaseCatalogMilestones)}{:else}{t(
                    K.ReleaseCatalogArchive,
                  )} ({complete.length}){/if}
                <ChevronDown
                  class={allVersions ? 'size-3.5 rotate-180' : 'size-3.5'}
                  aria-hidden="true"
                />
              </button>
            </div>
          {/if}
          <div id="release-index">
            {#if allVersions}
              <label
                class="mb-2 flex min-h-11 items-center gap-2 border border-border bg-card px-3 text-muted-foreground focus-within:ring-2 focus-within:ring-ring"
              >
                <Search class="size-4 shrink-0" aria-hidden="true" />
                <input
                  type="search"
                  aria-label={t(K.ReleaseCatalogSearch)}
                  placeholder={t(K.ReleaseCatalogSearch)}
                  class="min-h-11 min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none"
                  bind:value={query}
                  oninput={() => (limit = pageSize)}
                />
              </label>
            {/if}
            {#if matching.length === 0}
              <p
                role="status"
                class="border-t border-border py-3 text-sm text-muted-foreground"
              >
                {t(K.ReleaseCatalogNoMatches)}
              </p>
            {:else}
              <ul class="nk-list divide-y divide-border">
                {#each allVersions ? matching.slice(0, limit) : matching as release (release.tag)}
                  {@const compatibility = compatibilityRows.get(release.tag)}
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
                  <li class="relative">
                    {#snippet releaseLabel()}
                      <Tag
                        class="size-5 shrink-0 text-muted-foreground"
                        aria-hidden="true"
                      />
                      <span class="min-w-0 flex-1">
                        <strong
                          class="block break-all text-base font-semibold leading-tight tabular-nums"
                          >{release.tag}</strong
                        >
                        {#if release.latest || release.baseline}
                          <span
                            id={statusId}
                            class="mt-0.5 flex flex-wrap gap-x-2 text-xs leading-tight text-muted-foreground"
                          >
                            {#if release.latest}<span
                                >{t(K.ReleaseCatalogLatest)}</span
                              >{/if}
                            {#if release.baseline}<span
                                >{t(K.ReleaseCatalogBaseline)}</span
                              >{/if}
                          </span>
                        {/if}
                      </span>
                    {/snippet}
                    {#snippet migrationNote()}
                      {#if compatibility && selectedGroup}
                        <span
                          id={compatibilityId}
                          class="block pb-2.5 pl-11 pr-3 text-xs"
                        >
                          <span class="block font-semibold">
                            {t(
                              compatibility.status === compatibilityKinds.direct
                                ? (directLabels.get(selectedGroup.contents) ||
                                    K.CompatibilityDirect)
                                : (compatibilityLabels.get(
                                    compatibility.status,
                                  ) || K.CompatibilityUnknown),
                            )}
                          </span>
                          <span
                            class="mt-0.5 flex flex-wrap gap-x-3 text-muted-foreground"
                          >
                            {#if selectedGroup.vaultStorage.status === StorageObservationStatus.Observed}
                              <span
                                >{t(K.ReleaseCatalogVaultSchema)}
                                {selectedGroup.vaultStorage
                                  .version}{#if 'version' in compatibility.migrationTarget}
                                  → {compatibility.migrationTarget.version}{/if}</span
                              >
                            {:else if 'version' in compatibility.migrationTarget}
                              <span
                                >{t(K.CompatibilityTargetVaultSchema)}
                                {compatibility.migrationTarget.version}</span
                              >
                            {/if}
                            {#if selectedGroup.keyringStorage.status === StorageObservationStatus.Observed}
                              <span
                                >{t(K.ReleaseCatalogKeyringSchema)}
                                {selectedGroup.keyringStorage.version}</span
                              >
                            {:else if selectedGroup.keyringStorage.status === StorageObservationStatus.Unsupported}
                              <span
                                >{t(K.ReleaseCatalogEnvelopeVersion)}
                                {selectedGroup.keyringStorage
                                  .envelopeVersion}</span
                              >
                            {/if}
                          </span>
                        </span>
                      {/if}
                      {#if release.migration.kind === kinds.boundary && !compatibility}
                        <span
                          id={formatId}
                          class="block pb-2.5 pl-11 pr-3 text-xs text-muted-foreground"
                        >
                          {t(K.ReleaseCatalogMigration)} · {t(
                            formatLabel(release.migration.from),
                          )} → {t(formatLabel(release.migration.to))}
                        </span>
                      {/if}
                    {/snippet}
                    {#if release.active || compatibility?.status === compatibilityKinds.incompatible || (selectedGroup && selectedGroup.state === compatibilityKinds.staged)}
                      <div class="mr-11">
                        <div class="flex min-h-14 items-center gap-2.5 px-3">
                          {@render releaseLabel()}
                          {#if release.active}
                            <span
                              class="inline-flex items-center gap-1 text-xs text-muted-foreground"
                              ><Check class="size-3.5" aria-hidden="true" />{t(
                                K.ReleaseCatalogCurrent,
                              )}</span
                            >
                          {/if}
                        </div>
                        {@render migrationNote()}
                      </div>
                    {:else}
                      <a
                        href={release.path}
                        referrerpolicy="no-referrer"
                        aria-describedby={[statusId, formatId, compatibilityId]
                          .filter(Boolean)
                          .join(' ')}
                        aria-label={t(K.ReleaseCatalogOpen) + ' ' + release.tag}
                        class="group mr-11 block hover:bg-accent focus-visible:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
                      >
                        <span class="flex min-h-14 items-center gap-2.5 px-3">
                          {@render releaseLabel()}
                          <span
                            class="inline-flex shrink-0 items-center gap-1.5 text-sm font-semibold group-hover:underline group-focus-visible:underline"
                            >{t(K.ReleaseCatalogOpen)}<ArrowRight
                              class="size-4"
                              aria-hidden="true"
                            /></span
                          >
                        </span>
                        {@render migrationNote()}
                      </a>
                    {/if}
                    <details class="group">
                      <summary
                        aria-label={release.tag +
                          ' · ' +
                          t(K.ReleaseCatalogSource)}
                        class="absolute right-0 top-0 flex min-h-14 w-11 cursor-pointer list-none items-center justify-center text-muted-foreground before:absolute before:inset-y-3.5 before:left-0 before:border-l before:border-border hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
                      >
                        <Info class="size-4" aria-hidden="true" />
                      </summary>
                      <div
                        class="border-t border-border bg-muted/40 px-3 py-2.5 text-xs text-muted-foreground"
                      >
                        {#if release.migration.kind === kinds.boundary && compatibility}
                          <p class="mb-2">
                            {t(K.ReleaseCatalogMigration)} · {t(
                              formatLabel(release.migration.from),
                            )} → {t(formatLabel(release.migration.to))}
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
                <button
                  type="button"
                  class="min-h-11 text-sm font-medium underline underline-offset-4 focus-visible:ring-2 focus-visible:ring-ring"
                  onclick={() => (limit += pageSize)}
                  >{t(K.ReleaseCatalogMore)}</button
                >
              {/if}
            {/if}
          </div>
        {/if}
      {/await}
    </section>
  </main>
</div>
