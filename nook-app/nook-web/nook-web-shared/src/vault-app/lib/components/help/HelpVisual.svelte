<script lang="ts">
  import { HelpArticleId, type HelpArticle } from '$lib/content/help'
  import type { VaultState } from '$lib/vault.svelte'
  import HelpSyncVisual from './HelpSyncVisual.svelte'
  import HelpDataVisual from './HelpDataVisual.svelte'
  import HelpAccessVisual from './HelpAccessVisual.svelte'

  let { vault, article }: { vault: VaultState; article: HelpArticle } = $props()
</script>

<figure
  class="mx-auto my-6 w-full max-w-[38rem] text-primary"
  aria-label={article.title}
  data-testid="help-visual"
>
  {#if article.id === HelpArticleId.Sync || article.id === HelpArticleId.Invite || article.id === HelpArticleId.Join || article.id === HelpArticleId.Receive || article.id === HelpArticleId.Conflicts || article.id === HelpArticleId.Technical}
    <HelpSyncVisual {vault} {article} />
  {:else if article.id === HelpArticleId.Import || article.id === HelpArticleId.Export || article.id === HelpArticleId.Extension}
    <HelpDataVisual {article} />
  {:else}
    <HelpAccessVisual {article} />
  {/if}
</figure>

<style>
  figure {
    container-type: inline-size;
  }
</style>
