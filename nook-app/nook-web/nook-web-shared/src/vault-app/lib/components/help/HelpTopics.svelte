<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Button } from '$lib/components/ui/button'
  import {
    ArrowLeftRight,
    ArrowRightLeft,
    BookOpen,
    ChevronDown,
    Cloud,
    Download,
    FileLock2,
    Fingerprint,
    KeyRound,
    LifeBuoy,
    LockKeyhole,
    MonitorSmartphone,
    Plus,
    Puzzle,
    ScanQrCode,
    ShieldCheck,
    Smartphone,
    TriangleAlert,
    Upload,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { HelpArticleId, type HelpGroup } from '$lib/content/help'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    groups,
    resultCount,
    active,
    onSelect,
    expanded = $bindable(false),
  }: {
    vault: VaultState
    groups: readonly HelpGroup[]
    resultCount: number
    active: HelpArticleId
    expanded: boolean
    onSelect: (id: HelpArticleId) => void
  } = $props()

  const icons = {
    [HelpArticleId.HowItWorks]: BookOpen,
    [HelpArticleId.Create]: Plus,
    [HelpArticleId.Unlock]: Fingerprint,
    [HelpArticleId.Switch]: ArrowLeftRight,
    [HelpArticleId.Save]: KeyRound,
    [HelpArticleId.Import]: Download,
    [HelpArticleId.Export]: Upload,
    [HelpArticleId.Extension]: Puzzle,
    [HelpArticleId.Sentinel]: ShieldCheck,
    [HelpArticleId.Sync]: Cloud,
    [HelpArticleId.Invite]: MonitorSmartphone,
    [HelpArticleId.Receive]: ScanQrCode,
    [HelpArticleId.Join]: Smartphone,
    [HelpArticleId.Conflicts]: ArrowRightLeft,
    [HelpArticleId.Recover]: LifeBuoy,
    [HelpArticleId.Lost]: TriangleAlert,
    [HelpArticleId.Privacy]: LockKeyhole,
    [HelpArticleId.Technical]: FileLock2,
  } satisfies Record<HelpArticleId, typeof BookOpen>

  const toggle = new FormControlFocus<HTMLButtonElement>()
  const topicsId = $props.id()

  function closeTopics(event: KeyboardEvent): void {
    if (event.key === 'Escape' && expanded) {
      expanded = false
      toggle.focus()
    }
  }
  const resultSummary = $derived<Parameters<typeof vault.t>[0]>({
    key: I18N_KEYS.HelpResultSummary,
    replacements: { count: String(resultCount) },
  });
</script>

<nav
  aria-label={vault.t(I18N_KEYS.HelpTopics)}
  data-testid="help-navigation"
  class="min-w-0"
>
  <Button
    {@attach toggle.attach}
    variant="plain"
    class="flex min-h-11 w-full items-center justify-between gap-3 border border-input bg-card px-3 text-sm font-medium focus-visible:outline-2 focus-visible:outline-ring md:hidden"
    data-testid="help-topic-toggle"
    aria-controls={topicsId}
    aria-expanded={expanded}
    onclick={() => (expanded = !expanded)}
    onkeydown={closeTopics}
  >
    {#if resultCount}
      <span>{vault.t(resultSummary)}</span>
    {:else}
      {vault.t(I18N_KEYS.HelpTopics)}
    {/if}
    <ChevronDown
      class={expanded ? 'size-4 rotate-180' : 'size-4'}
      aria-hidden="true"
    />
  </Button>
  <div
    id={topicsId}
    class="space-y-5 max-md:max-h-[50svh] max-md:overflow-y-auto max-md:border-x max-md:border-b max-md:border-input max-md:bg-card max-md:py-3 {expanded
      ? ''
      : 'max-md:hidden'}"
  >
    {#each groups as group (group.id)}
      <div role="group" aria-label={group.title}>
        <p class="nk-label mb-1.5 px-3">{group.title}</p>
        {#each group.articles as article (article.id)}
          {@const Icon = icons[article.id]}
          <Button
            variant="plain"
            class="topic"
            aria-current={article.id === active ? 'page' : false}
            data-testid="help-navigation-{article.id}"
            onclick={() => onSelect(article.id)}
            onkeydown={closeTopics}
          >
            <Icon class="size-4 shrink-0" aria-hidden="true" />
            <span>{article.title}</span>
          </Button>
        {/each}
      </div>
    {/each}
  </div>
</nav>

<style>
  nav :global(.topic) {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.375rem;
    width: 100%;
    padding: 0.45rem 0.75rem;
    font-size: 0.875rem;
    line-height: 1.3;
    text-align: start;
    overflow-wrap: anywhere;
  }
  nav :global(.topic:hover) {
    background: var(--card);
  }
  nav :global(.topic[aria-current='page']) {
    color: var(--accent-foreground);
    background: var(--accent);
    box-shadow: inset 3px 0 var(--primary);
    font-weight: 600;
  }
  nav :global(.topic:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
</style>
