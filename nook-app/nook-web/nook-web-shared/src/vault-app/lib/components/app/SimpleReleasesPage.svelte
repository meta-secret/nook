<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { ArrowRight, ChevronDown, Search } from '@lucide/svelte'
  import { translate_key, type NookAppLocale } from '$app-wasm'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import { ColorMode } from '$lib/app/theme'
  import { ApplicationPath } from '$lib/runtime/routes'
  import NookLogo from '$lib/components/NookLogo.svelte'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import ReleaseSource from './ReleaseSource.svelte'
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
  const pageSize = 30
  let allVersions = $state(false)
  let query = $state('')
  let limit = $state(pageSize)
  let heading: HTMLHeadingElement
  const t = (key: I18nKey) => translate_key(locale, key)
  const language: NookAppLocale = $derived(locale === 'ru' ? 'en' : 'ru')
  const returnHref = ApplicationPath.current.link('/')
  function close() {
    if (embedded) window.history.back()
    else window.location.assign(returnHref)
  }
  function switchLanguage() {
    locale = language
    window.history.replaceState(
      window.history.state,
      '',
      simpleReleaseArchive.localizedHref(locale),
    )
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
    </a>
    <button
      type="button"
      class="nk-cut-foot min-h-11 rounded-lg border border-border/40 bg-background/60 px-3 text-sm font-medium hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
      aria-label={t(K.ReleaseCatalogLanguage)}
      onclick={switchLanguage}
      >{language === 'ru' ? 'Русский' : 'English'}</button
    >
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
    <section
      aria-labelledby="running-build"
      class="mb-5 flex flex-wrap items-baseline gap-x-3 border-y border-border bg-card px-3"
    >
      <h2 id="running-build" class="py-3 text-sm text-muted-foreground">
        {t(K.ReleaseCatalogRunning)}
      </h2>
      <div class="min-w-0 flex-1">
        {#if build.kind === kinds.unknown}
          <span
            data-testid="release-running-build"
            class="text-sm font-semibold">{t(K.ReleaseCatalogUnknown)}</span
          >
        {:else}
          {@const name =
            build.kind === kinds.tagged
              ? build.tag
              : t(
                  build.kind === kinds.preview
                    ? K.ReleaseCatalogPreview
                    : K.ReleaseCatalogDevelopment,
                )}
          <ReleaseSource
            commit={build.commit}
            label={t(K.ReleaseCatalogSource)}
            {name}
          >
            <span
              class="break-words text-sm font-semibold"
              data-testid="release-running-build">{name}</span
            >
            {#if build.kind === kinds.preview}<span
                class="break-all font-mono text-xs text-muted-foreground"
                >{build.preview}</span
              >{/if}
          </ReleaseSource>
        {/if}
      </div>
    </section>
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
              onclick={() => (listing = simpleReleaseArchive.load())}
              >{t(K.ReleaseCatalogRetry)}</button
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
              <ul class="divide-y divide-border border-y border-border">
                {#each allVersions ? matching.slice(0, limit) : matching as release (release.tag)}
                  <li
                    class="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-x-3 px-1"
                  >
                    <ReleaseSource
                      name={release.tag}
                      commit={release.commit}
                      label={t(K.ReleaseCatalogSource)}
                    >
                      <strong
                        class="break-all text-sm font-semibold tabular-nums"
                        >{release.tag}</strong
                      >
                      {#if release.latest}<span
                          class="text-xs text-muted-foreground"
                          >{t(K.ReleaseCatalogLatest)}</span
                        >{/if}
                      {#if release.baseline}<span
                          class="text-xs text-muted-foreground"
                          >{t(K.ReleaseCatalogBaseline)}</span
                        >{/if}
                    </ReleaseSource>
                    {#if release.active}
                      <span
                        class="inline-flex min-h-11 items-center text-xs font-medium text-muted-foreground"
                        >{t(K.ReleaseCatalogCurrent)}</span
                      >
                    {:else}
                      <a
                        href={release.path}
                        referrerpolicy="no-referrer"
                        aria-label={t(K.ReleaseCatalogOpen) + ' ' + release.tag}
                        class="inline-flex min-h-11 items-center gap-1.5 px-1 text-sm font-medium hover:underline hover:underline-offset-4 focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {t(K.ReleaseCatalogOpen)}<ArrowRight
                          class="size-3.5"
                          aria-hidden="true"
                        />
                      </a>
                    {/if}
                    {#if release.migration.kind === kinds.boundary}
                      <p
                        class="col-span-2 -mt-1 pb-2.5 text-xs text-muted-foreground"
                      >
                        {t(K.ReleaseCatalogMigration)}
                      </p>
                    {/if}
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
