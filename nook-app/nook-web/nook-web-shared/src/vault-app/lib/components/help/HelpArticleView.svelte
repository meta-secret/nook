<script lang="ts">
  import { ArrowRight, Lightbulb } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { HelpArticleId, type HelpArticle } from '$lib/content/help'
  import type { VaultState } from '$lib/vault.svelte'
  import { ApplicationRoutePresentation } from '$lib/content/legal'
  import DeviceLocations from '../login/DeviceLocations.svelte'

  let {
    vault,
    article,
    articles,
    onSelect,
  }: {
    vault: VaultState
    article: HelpArticle
    articles: readonly HelpArticle[]
    onSelect: (id: HelpArticleId) => void
  } = $props()

  const related = $derived(
    article.related.flatMap((id) => articles.filter((item) => item.id === id)),
  )
  const heading = $props.id()
</script>

<article
  class="nk-frame-tab min-w-0 p-4 wrap-anywhere sm:p-6 lg:p-8"
  data-testid="help-section-{article.id}"
  aria-labelledby={heading}
>
  <h2
    id={heading}
    tabindex="-1"
    class="scroll-mt-8 text-xl font-semibold tracking-tight outline-none sm:text-2xl"
  >
    {article.title}
  </h2>
  <p
    class="mt-2 max-w-[66ch] leading-relaxed text-pretty text-muted-foreground"
  >
    {article.intro}
  </p>
  {#if article.id === HelpArticleId.HowItWorks}
    <figure
      class="mx-auto my-6 max-w-[35rem]"
      aria-label={vault.t(I18N_KEYS.FirstRunLocalFirstDiagramDescription)}
      data-testid="help-device-diagram"
    >
      <DeviceLocations {vault} compact />
    </figure>
  {/if}
  <ol class="my-6 grid gap-4">
    {#each article.steps as step, index (index)}
      <li class="flex items-start gap-3 sm:gap-4">
        <span
          class="grid size-7 shrink-0 place-items-center rounded-full border border-input font-mono text-sm font-medium text-primary"
          aria-hidden="true"
        >
          {index + 1}
        </span>
        <span class="max-w-[64ch] leading-relaxed text-pretty">{step}</span>
      </li>
    {/each}
  </ol>
  {#if article.tip}
    <aside
      class="flex items-start gap-3 border-l-2 border-primary bg-background px-4 py-3 text-sm leading-relaxed"
    >
      <Lightbulb
        class="mt-0.5 size-4 shrink-0 text-primary"
        aria-hidden="true"
      />
      <p class="max-w-[68ch]">
        <strong class="mr-1 font-semibold">{vault.t(I18N_KEYS.HelpTip)}</strong>
        {article.tip}
      </p>
    </aside>
  {/if}
  {#if article.id === HelpArticleId.Privacy}
    <nav
      class="flex flex-wrap my-4 gap-x-5 gap-y-1 text-sm text-muted-foreground"
      aria-label={vault.t(I18N_KEYS.LegalDocumentsLabel)}
    >
      <a
        href={new ApplicationRoutePresentation('/privacy.html').appPath()}
        class="underline underline-offset-4 hover:text-foreground"
        >{vault.t(I18N_KEYS.LegalPrivacyPolicy)}</a
      >
      <a
        href={new ApplicationRoutePresentation('/terms.html').appPath()}
        class="underline underline-offset-4 hover:text-foreground"
        >{vault.t(I18N_KEYS.LegalTermsOfService)}</a
      >
    </nav>
  {/if}
  {#if related.length}
    <nav
      class="mt-6 border-t border-border pt-5"
      aria-label={vault.t(I18N_KEYS.HelpRelated)}
    >
      <h3 class="nk-label mb-2">{vault.t(I18N_KEYS.HelpRelated)}</h3>
      <div class="flex flex-wrap gap-x-5">
        {#each related as topic (topic.id)}
          <button
            type="button"
            class="inline-flex min-h-11 items-center gap-2 text-left text-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-ring"
            data-testid="help-related-{topic.id}"
            onclick={() => onSelect(topic.id)}
          >
            {topic.title}
            <ArrowRight class="size-4 shrink-0" aria-hidden="true" />
          </button>
        {/each}
      </div>
    </nav>
  {/if}
</article>
