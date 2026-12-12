<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { onMount, tick } from 'svelte'
  import { Search, SearchX, X } from '@lucide/svelte'
  import { configured_vault_application_is_sentinel } from '$app-wasm'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import HelpTopics from './help/HelpTopics.svelte'
  import HelpArticleView from './help/HelpArticleView.svelte'
  import {
    type HelpArticleId,
    type HelpCatalogRequest,
    type HelpSearchRequest,
    helpGroups,
    searchHelp,
  } from '$lib/content/help'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault, onClose }: { vault: VaultState; onClose: () => void } = $props()

  const sentinel = configured_vault_application_is_sentinel()
  const groups = $derived.by(() => {
    const catalog: HelpCatalogRequest = {
      translate: (key) => vault.t(key),
      sentinel,
    }
    return helpGroups(catalog)
  })
  const articles = $derived(groups.flatMap((group) => group.articles))
  // Search belongs to this mounted reader only, including when Help is opened from a locked vault.
  let query = $state('')
  let expanded = $state(false)
  let choice = $state<{ query: string; id: HelpArticleId }>()
  const matches = $derived.by(() => {
    const request: HelpSearchRequest = { groups, query }
    return searchHelp(request)
  })
  const results = $derived(matches.flatMap((group) => group.articles))
  const current = $derived(
    (choice?.query === query &&
      results.find((article) => article.id === choice?.id)) ||
      results[0],
  )
  let title: HTMLHeadingElement
  const input = new FormControlFocus<HTMLInputElement>()
  let reader: HTMLDivElement

  onMount(() => title.focus())

  function clearSearch(): void {
    expanded = false
    if (current) choice = { id: current.id, query: '' }
    query = ''
    input.focus()
  }

  async function openTopic(id: HelpArticleId): Promise<void> {
    expanded = false
    if (!results.some((article) => article.id === id)) query = ''
    choice = { id, query }
    await tick()
    const heading = reader.querySelector<HTMLHeadingElement>('article h2')
    const focus: FocusOptions = { preventScroll: true }
    const scroll: ScrollIntoViewOptions = { block: 'nearest' }
    heading?.focus(focus)
    heading?.scrollIntoView(scroll)
  }

  function searchKey(event: KeyboardEvent): void {
    if (event.isComposing) return
    if (event.key === 'Escape' && query) {
      event.preventDefault()
      clearSearch()
    } else if (event.key === 'Enter' && current) {
      event.preventDefault()
      void openTopic(current.id)
    }
  }
</script>

<div data-testid="help-page" class="space-y-4">
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex items-center gap-3">
      <BackButton
        label={vault.t(I18N_KEYS.CommonBack)}
        testId="help-close-btn"
        onBack={onClose}
      />
      <h1
        bind:this={title}
        tabindex="-1"
        class="text-2xl font-semibold tracking-tight outline-none sm:text-3xl"
      >
        {vault.t(I18N_KEYS.HelpTitle)}
      </h1>
    </div>
    <div
      class="flex min-h-11 w-full items-center gap-2 border border-input bg-card pl-3 focus-within:ring-2 focus-within:ring-ring md:max-w-sm"
    >
      <Search
        class="size-4 shrink-0 text-muted-foreground"
        aria-hidden="true"
      />
      <Input
        variant="plain"
        type="search"
        class="min-w-0 flex-1 bg-transparent py-2 pr-2 outline-none placeholder:text-muted-foreground md:text-sm [&::-webkit-search-cancel-button]:hidden"
        aria-label={vault.t(I18N_KEYS.HelpSearch)}
        placeholder={vault.t(I18N_KEYS.HelpSearch)}
        data-testid="help-search"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        {@attach input.attach}
        bind:value={query}
        onkeydown={searchKey}
      />
      {#if query}
        <Button
          class="grid size-11 shrink-0 place-items-center text-muted-foreground hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
          variant="plain"
          data-testid="help-search-clear"
          aria-label={vault.t(I18N_KEYS.HelpClearSearch)}
          onclick={clearSearch}
        >
          <X class="size-4" aria-hidden="true" />
        </Button>
      {/if}
    </div>
  </header>
  <div class="sr-only" role="status" aria-atomic="true">
    {#if query.trim()}
      {results.length
        ? vault.t(I18N_KEYS.HelpResults) + ' ' + results.length
        : vault.t(I18N_KEYS.HelpNoResults)}
    {/if}
  </div>
  <div bind:this={reader} class="min-w-0">
    {#if current}
      <div
        class="grid min-w-0 grid-cols-1 items-start gap-3 md:grid-cols-[minmax(14rem,17rem)_minmax(0,1fr)] md:gap-5"
      >
        <HelpTopics
          {vault}
          groups={matches}
          resultCount={query.trim() ? results.length : 0}
          active={current.id}
          bind:expanded
          onSelect={openTopic}
        />
        <HelpArticleView
          {vault}
          article={current}
          {articles}
          onSelect={openTopic}
        />
      </div>
    {:else}
      <section
        class="nk-frame-tab grid justify-items-center gap-3 px-6 py-12 text-center"
        data-testid="help-no-results"
      >
        <SearchX class="size-7 text-muted-foreground" aria-hidden="true" />
        <h2 class="text-xl font-semibold">
          {vault.t(I18N_KEYS.HelpNoResults)}
        </h2>
        <p class="text-sm text-muted-foreground">
          {vault.t(I18N_KEYS.HelpSearchHint)}
        </p>
        <Button
          variant="text-action"
          class="px-3 text-primary"
          onclick={clearSearch}
        >
          {vault.t(I18N_KEYS.HelpClearSearch)}
        </Button>
      </section>
    {/if}
  </div>
</div>
