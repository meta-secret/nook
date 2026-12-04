<script lang="ts">
  import { HelpArticleId, type HelpArticle } from '$lib/content/help'

  let { article }: { article: HelpArticle } = $props()
</script>

{#snippet safe(x: number, y: number, size: number)}
  <g transform="translate({x} {y}) scale({size})">
    <rect class="dots" x="-24" y="-24" width="48" height="48" rx="6" />
    <rect x="-17" y="-17" width="34" height="34" rx="3" />
    <circle r="7" />
    <path d="M0-7v-4 M7 0h4 M0 7v4 M-7 0h-4 M-18-9v4 M-18 5v4" />
  </g>
{/snippet}

{#snippet ring(x: number, y: number)}
  <g transform="translate({x} {y})">
    <circle class="dots" r="28" />
    <circle cy="-7" r="13" />
    <path d="M-6 2a6 6 0 1 1 0 12 6 6 0 1 1 0-12Zm0 12v9h4m8-21a5 5 0 1 1 5 9 5 5 0 1 1-5-9Zm5 9 5 8 3-2" />
  </g>
{/snippet}

{#snippet arrow(x: number, y: number)}
  <path d="M{x - 5} {y - 5}l5 5-5 5" />
{/snippet}

{#snippet phone(x: number)}
  <g transform="translate({x} 40)">
    <rect class="dots" x="-17" y="-29" width="34" height="58" rx="5" />
    <path d="M-4-23h8 M-4 22h8" />
  </g>
{/snippet}

{#snippet lock(x: number, y: number, open = false)}
  <g transform="translate({x} {y})">
    <rect class="paper" x="-12" y="-5" width="24" height="19" rx="3" />
    <path d={open ? 'M-7-5v-5a7 7 0 0 1 14-1' : 'M-7-5v-5a7 7 0 0 1 14 0v5'} />
    <path d="M0 3v4" stroke-width="3" />
  </g>
{/snippet}

<div
  class="scene"
  data-testid={article.id === HelpArticleId.HowItWorks ? 'help-device-diagram' : 'help-access-illustration'}
  data-article={article.id}
>
  <svg viewBox="0 0 432 84" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    {#if article.id === HelpArticleId.HowItWorks}
      <g transform="translate(72 42) rotate(-40)">
        <circle class="dots" cx="-12" r="16" />
        <circle cx="-12" r="9" />
        <path d="M4-4h26v9h-5V1h-6v4H4" />
      </g>
      <path class="trace" d="M105 42H179M253 42h38q10 0 10-10v-2q0-10 10-10h29M291 42q10 0 10 10v2q0 10 10 10h29" />
      {@render arrow(179, 42)}
      {@render ring(216, 42)}
      {@render safe(360, 20, 0.7)}
      {@render safe(360, 64, 0.7)}
    {:else if article.id === HelpArticleId.Create}
      <rect class="dots" x="46" y="24" width="52" height="48" rx="8" />
      <circle cx="66" cy="43" r="6" />
      <path d="M55 59c0-12 20-12 20 0M84 47v11h3m-3-11a4 4 0 1 1 0-8 4 4 0 1 1 0 8Z" />
      <path class="trace" d="M106 48h66M128 48q12 0 12-12V20q0-12 12-12h166q12 0 12 12v18q0 10 8 10" />
      {@render arrow(172, 48)}
      {@render arrow(338, 48)}
      <path class="dots" d="M198 66a14 14 0 1 1 1-28 19 19 0 0 1 37 4 12 12 0 0 1 1 24Z" />
      <path d="M205 50h20l-4-4m6 10h-20l4 4" />
      {@render phone(360)}
      {@render lock(360, 41)}
    {:else if article.id === HelpArticleId.Unlock}
      <rect class="dots" x="63" y="12" width="90" height="60" rx="6" />
      <path d="M64 27h88M72 20h1m6 0h1m6 0h1" />
      <circle cx="108" cy="43" r="7" />
      <path d="M94 62c1-14 27-14 28 0" />
      <path class="trace" d="M165 42h30m42 0h30" />
      <path d="M207 42h18m-9-9v18" />
      <circle class="dots" cx="324" cy="42" r="31" />
      <path d="M307 43a17 17 0 0 1 34-2M305 50q2-1 2-3M310 55c6-7 2-12 6-18 5-9 18-4 18 5q0 8 6 12M315 58c8-8 1-20 9-20 7 0 0 10 11 20M324 44q0 10-4 17m5-5 5 5" />
    {:else if article.id === HelpArticleId.Switch}
      {@render ring(77, 42)}
      <path class="trace" d="M108 42h25" />
      {@render safe(159, 42, 0.85)}
      <circle class="paper" cx="96" cy="62" r="10" />
      <path d="M91 62l4 4 6-8M198 36h36l-6-6m6 18h-36l6 6" />
      <g class="quiet">
        {@render ring(288, 42)}
        <path class="trace" d="M319 42h24" />
        {@render safe(370, 42, 0.85)}
      </g>
    {:else if article.id === HelpArticleId.Save}
      <rect class="dots" x="49" y="10" width="118" height="64" rx="5" />
      <path d="M50 25h116M58 18h1m6 0h1m6 0h1M63 39h44" />
      <path stroke-dasharray="0 6" stroke-width="4" d="M63 56h37" />
      <path d="M130 51h21m-8-8 8 8-8 8" />
      <path class="trace" d="M181 42h69" />
      {@render arrow(250, 42)}
      {@render safe(324, 42, 1.25)}
      <circle class="paper" cx="352" cy="64" r="12" />
      <path d="M346 64l4 4 8-9" />
    {:else if article.id === HelpArticleId.Sentinel}
      {#each [62, 108, 154] as x, index (x)}
        <g transform="translate({x} 38)" class:quiet={index === 2}>
          <circle class="dots" r="20" />
          <circle cy="-5" r="5" />
          <path d="M-10 9c0-10 20-10 20 0" />
          {#if index < 2}
            <path d="M-5 30l4 4 7-8" />
          {/if}
        </g>
      {/each}
      <path class="trace" d="M186 42h97" />
      {@render arrow(283, 42)}
      <circle class="dots" cx="324" cy="42" r="30" />
      {@render lock(324, 44, true)}
    {:else if article.id === HelpArticleId.Recover}
      <rect class="dots" x="38" y="15" width="68" height="54" rx="4" />
      <path d="M50 29h15m7 0h20M50 42h23m7 0h12M50 55h10m7 0h25" />
      <path d="M135 42h18m-9-9v18" />
      <path class="dots" d="M197 13h26l12 12v46h-38z" />
      <path d="M222 14v13h12" />
      {@render lock(216, 48)}
      <path class="trace" d="M249 42h73" />
      {@render arrow(322, 42)}
      {@render ring(360, 42)}
    {:else if article.id === HelpArticleId.Privacy}
      {@render phone(108)}
      <path d="M99 33h18m-18 7h18m-18 7h11" />
      <path class="trace" d="M139 42h53M240 42h32" />
      {@render lock(216, 42)}
      {@render arrow(272, 42)}
      <path class="dots" d="M301 65a18 18 0 0 1 0-36 25 25 0 0 1 48 5 16 16 0 0 1 0 31Z" />
      <path stroke-dasharray="0 6" stroke-width="3" d="M306 41h36m-36 7h36m-36 7h36" />
    {:else if article.id === HelpArticleId.Lost}
      {@render phone(72)}
      <path d="M63 40l6 6 12-13" />
      <path class="trace" d="M101 42h96M235 42h96" />
      <path d="M207 33l18 18m0-18-18 18" />
      <g class="quiet">
        {@render phone(360)}
        <path d="M353 37h14m-14 7h14" />
      </g>
    {/if}
  </svg>
  <div class="labels">
    {#if article.visual.id === HelpArticleId.HowItWorks}
      <span>{article.visual.labels.deviceKey}</span>
      <span>{article.visual.labels.keyring}</span>
      <span>{article.visual.labels.vaults}</span>
    {:else if article.visual.id === HelpArticleId.Create}
      <span>{article.visual.labels.passkey}</span>
      <span>{article.visual.labels.cloudSync}</span>
      <span class="between">{article.visual.labels.or}</span>
      <span>{article.visual.labels.localOnly}</span>
    {:else if article.visual.id === HelpArticleId.Switch}
      <span>{article.visual.labels.selectedKeyring}</span>
      <span class="quiet">{article.visual.labels.otherKeyring}</span>
    {:else if article.visual.id === HelpArticleId.Unlock}
      <span>{article.visual.labels.browserProfile}</span>
      <span class="sr-only">{article.visual.labels.and}</span>
      <span>{article.visual.labels.originalPasskey}</span>
    {:else if article.visual.id === HelpArticleId.Save}
      <span>{article.visual.labels.login}</span>
      <span>{article.visual.labels.savedLogin}</span>
    {:else if article.visual.id === HelpArticleId.Sentinel}
      <span>{article.visual.labels.threshold}</span>
      <span>{article.visual.labels.unlocked}</span>
    {:else if article.visual.id === HelpArticleId.Recover}
      <span>{article.visual.labels.recoveryWords}</span>
      <span class="sr-only">{article.visual.labels.and}</span>
      <span>{article.visual.labels.encryptedData}</span>
      <span>{article.visual.labels.keyring}</span>
    {:else if article.visual.id === HelpArticleId.Privacy}
      <span>{article.visual.labels.onDevice}</span>
      <span>{article.visual.labels.inCloud}</span>
    {:else if article.visual.id === HelpArticleId.Lost}
      <span>{article.visual.labels.trustedDevice}</span>
      <span>{article.visual.labels.removeAccess}</span>
      <span>{article.visual.labels.lostDevice}</span>
    {/if}
  </div>
</div>

<style>
  .scene {
    max-width: 30rem;
    margin-inline: auto;
  }
  svg {
    display: block;
    width: 100%;
  }
  .paper {
    fill: var(--card);
  }
  .dots {
    stroke-dasharray: 0 4;
    stroke-width: 2.5;
  }
  .quiet, .trace, .between {
    color: var(--muted-foreground);
  }
  g.quiet {
    stroke: currentColor;
  }
  .trace {
    stroke: currentColor;
    stroke-dasharray: 0 5;
    opacity: 0.72;
  }
  .labels {
    position: relative;
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    margin-top: .4rem;
    font-size: .8125rem;
    font-weight: 600;
    line-height: 1.35;
    color: var(--foreground);
    text-align: center;
    text-wrap: balance;
    overflow-wrap: normal;
  }
  span {
    padding-inline: .25rem;
  }
  .between {
    position: absolute;
    left: 66.6667%;
    transform: translateX(-50%);
    font-weight: 400;
  }
  [data-article="create"] span:not(:first-child, .between) {
    padding-inline: 1rem;
  }
  @container (width < 22rem) {
    .labels {font-size: .75rem;}
    [data-article="recover"] .labels {
      grid-template-columns: repeat(3, minmax(min-content, 1fr));
      column-gap: .5rem;
    }
    [data-article="recover"] span {
      padding-inline: 0;
    }
    [data-article="create"] .between {
      top: -2rem;
      background: var(--card);
      padding-inline: .125rem;
    }
    [data-article="create"] span:not(:first-child, .between) {
      padding-inline: .125rem;
    }
  }
</style>
