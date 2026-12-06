<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { ArrowRight, Check, Tag } from '@lucide/svelte'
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
  <main class="mx-auto w-full max-w-2xl px-4 pb-12 pt-7 sm:px-6 sm:pt-12">
    <div class="mb-7 flex items-center gap-4 sm:mb-9">
      <BackButton
        label={t(K.ReleaseCatalogBack)}
        testId="release-return"
        onBack={close}
      />
      <h1
        bind:this={heading}
        tabindex="-1"
        class="text-3xl font-semibold tracking-tight outline-none"
      >
        {t(K.ReleaseCatalogChooser)}
      </h1>
    </div>
    <section
      aria-labelledby="running-build"
      class="border border-border bg-card px-4 py-4 sm:px-5"
    >
      <h2 id="running-build" class="text-sm font-medium text-muted-foreground">
        {t(K.ReleaseCatalogRunning)}
      </h2>
      <div
        class="mt-1 text-xl font-semibold tracking-tight"
        data-testid="release-running-build"
      >
        {#if build.kind === kinds.tagged}{build.tag}
        {:else if build.kind === kinds.development}{t(K.ReleaseCatalogDevelopment)}
        {:else if build.kind === kinds.preview}{t(K.ReleaseCatalogPreview)}
        {:else}{t(K.ReleaseCatalogUnknown)}{/if}
      </div>
      {#if build.kind === kinds.unknown}
        <p class="mt-2 text-sm text-muted-foreground">
          {t(K.ReleaseCatalogUnknownDetail)}
        </p>
      {:else}
        <div
          class="mt-2 flex flex-wrap items-center gap-x-2 text-sm text-muted-foreground"
        >
          {#if build.kind === kinds.preview}<span class="break-all"
              >{build.preview}</span
            >{/if}
          <ReleaseSource
            commit={build.commit}
            label={t(K.ReleaseCatalogSource)}
          />
        </div>
      {/if}
    </section>
    <section aria-labelledby="release-list" class="mt-8">
      <h2 id="release-list" class="text-lg font-semibold tracking-tight">
        {t(K.ReleaseCatalogAvailable)}
      </h2>
      <p class="mb-4 mt-1 text-sm text-muted-foreground">
        {t(K.ReleaseCatalogGuide)}
      </p>
      {#await listing}
        <p role="status" class="border-t border-border py-4 text-sm">
          {t(K.ReleaseCatalogLoading)}
        </p>
      {:then model}
        {#if model.catalog.kind === kinds.unavailable}
          <div
            role="status"
            class="flex flex-wrap items-center justify-between gap-3 border-y border-border py-3"
          >
            <p class="text-sm">{t(K.ReleaseCatalogUnavailable)}</p>
            <button
              type="button"
              class="min-h-11 border border-border bg-card px-3 text-sm font-medium hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              onclick={() => (listing = simpleReleaseArchive.load())}
              >{t(K.ReleaseCatalogRetry)}</button
            >
          </div>
        {:else if model.catalog.releases.length === 0}
          <p class="border-y border-border py-4 text-sm text-muted-foreground">
            {t(K.ReleaseCatalogEmpty)}
          </p>
        {:else}
          <ul class="divide-y divide-border border-y border-border">
            {#each model.catalog.releases as release (release.tag)}
              <li class="flex min-h-20 items-center gap-3 py-3 sm:gap-4">
                <Tag
                  class="size-5 shrink-0 text-muted-foreground"
                  aria-hidden="true"
                />
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-baseline gap-x-2">
                    <strong class="break-all text-base font-semibold"
                      >{release.tag}</strong
                    >
                    {#if release.latest}<span
                        class="text-xs font-medium text-muted-foreground"
                        >{t(K.ReleaseCatalogLatest)}</span
                      >{/if}
                  </div>
                  <ReleaseSource
                    commit={release.commit}
                    label={t(K.ReleaseCatalogSource)}
                  />
                </div>
                {#if release.active}
                  <span
                    class="inline-flex items-center gap-1 text-sm font-medium"
                    ><Check class="size-4" aria-hidden="true" />{t(
                      K.ReleaseCatalogCurrent,
                    )}</span
                  >
                {:else}
                  <a
                    href={release.path}
                    referrerpolicy="no-referrer"
                    aria-label={t(K.ReleaseCatalogOpen) + ' ' + release.tag}
                    class="inline-flex min-h-11 shrink-0 items-center gap-2 border border-border bg-card px-3 text-sm font-semibold hover:border-foreground/60 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    {t(K.ReleaseCatalogOpen)}
                    <ArrowRight class="size-4" aria-hidden="true" /></a
                  >
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      {/await}
    </section>
  </main>
</div>
