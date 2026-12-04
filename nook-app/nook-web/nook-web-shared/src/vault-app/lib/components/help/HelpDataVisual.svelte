<script lang="ts">
  import { Check, FileKey2, KeyRound, QrCode, Vault, X } from '@lucide/svelte'
  import { HelpArticleId, type HelpArticle } from '$lib/content/help'

  let { article }: { article: HelpArticle } = $props()
  const visual = $derived(article.visual)
</script>

{#if visual.id === HelpArticleId.Export}
  <table>
    <thead>
      <tr>
        <th scope="col">{visual.labels.source}</th>
        <th scope="col">{visual.labels.format}</th>
      </tr>
    </thead>
    <tbody>
      {#each visual.formats as row (row.format)}
        <tr>
          <th scope="row">
            {#each row.sources as source (source)}
              <span>{source}</span>
            {/each}
          </th>
          <td>{row.format}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{:else if visual.id === HelpArticleId.Import}
  <div class="transfer">
    <div class="source">
      <FileKey2 aria-hidden="true" />
      <span>{visual.labels.managerFile}</span>
    </div>
    <span class="alternative">{visual.labels.or}</span>
    <div class="source">
      <QrCode aria-hidden="true" />
      <span>
        {visual.labels.googleAuthenticatorImportSource}
        <small>{visual.labels.qrSet}</small>
      </span>
    </div>
    <span class="merge" aria-hidden="true"></span>
    <div class="destination">
      <Vault aria-hidden="true" />
      {visual.labels.destination}
    </div>
  </div>
{:else if visual.id === HelpArticleId.Extension}
  <div class="sites">
    <div class="saved">
      <KeyRound aria-hidden="true" />
      <span
        >{visual.labels.savedLogin}<code>{visual.labels.exampleSite}</code
        ></span
      >
    </div>
    <div class="fork" aria-hidden="true"></div>
    <div class="site">
      <small>{visual.labels.matchingSite}</small>
      <code>{visual.labels.exampleSite}</code>
      <span class="result"
        ><Check aria-hidden="true" />{visual.labels.fillAvailable}</span
      >
    </div>
    <div class="site different">
      <small>{visual.labels.otherSite}</small>
      <code>{visual.labels.otherDomain}</code>
      <span class="result"><X aria-hidden="true" />{visual.labels.noFill}</span>
    </div>
  </div>
{/if}

<style>
  table,
  .transfer,
  .sites {
    width: 100%;
    font-size: 0.8125rem;
    line-height: 1.4;
    color: var(--foreground);
    overflow-wrap: anywhere;
  }

  table {
    table-layout: fixed;
    border-collapse: collapse;
    text-align: start;
  }

  th,
  td {
    text-align: start;
    padding-block: 0.48rem;
    vertical-align: middle;
  }

  th:first-child {
    width: 43%;
    padding-inline-end: 0.85rem;
  }

  th,
  .sites,
  .transfer {
    font-weight: 600;
  }

  thead {
    color: var(--muted-foreground);
    border-bottom: 1px solid var(--border);
  }

  tbody tr + tr {
    border-top: 1px dotted var(--border);
  }

  th span,
  small,
  code {
    display: block;
  }

  .transfer {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(2.5rem, 19%) minmax(0, 1fr);
    grid-template-rows: 1fr auto 1fr;
    align-items: center;
    column-gap: 0.5rem;
  }

  .source,
  .saved,
  .result {
    display: flex;
    align-items: center;
    gap: 0.65rem;
  }

  .source,
  .alternative {
    grid-column: 1;
  }

  .transfer :global(svg),
  .sites :global(svg) {
    flex: none;
    width: 1.6rem;
    height: 1.6rem;
    color: var(--primary);
    stroke-width: 1.65;
  }

  small,
  .alternative {
    font-size: inherit;
    font-weight: 400;
    color: var(--muted-foreground);
  }

  .alternative {
    padding: 0.3rem 0;
    padding-inline-start: 2.25rem;
  }

  .merge,
  .destination {
    grid-row: 1 / -1;
  }

  .merge {
    grid-column: 2;
    align-self: stretch;
    position: relative;
    background: linear-gradient(var(--primary), var(--primary)) 100% 50% / 50%
      1px no-repeat;
  }

  .merge::before,
  .merge::after,
  .fork::before {
    content: '';
    position: absolute;
  }

  .merge::before {
    inset: calc(25% - 0.38rem) 50% calc(25% - 0.38rem) 0;
    border: 1px dotted var(--muted-foreground);
    border-inline-start: 0;
  }

  .merge::after {
    top: 50%;
    right: 0;
    width: 0.45rem;
    height: 0.45rem;
    border-top: 1.5px solid var(--primary);
    border-right: 1.5px solid var(--primary);
    transform: translateY(-50%) rotate(45deg);
  }

  .destination {
    grid-column: 3;
    display: grid;
    justify-items: center;
    gap: 0.45rem;
    text-align: center;
  }

  .destination :global(svg) {
    width: 2.5rem;
    height: 2.5rem;
  }

  .sites {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    justify-items: center;
    row-gap: 0.45rem;
    text-align: center;
  }

  .saved,
  .fork {
    grid-column: 1 / -1;
  }

  .saved {
    text-align: start;
  }

  .fork {
    width: 50%;
    height: 0.8rem;
    margin-top: 0.8rem;
    position: relative;
    border: 1px dotted var(--muted-foreground);
    border-bottom: 0;
  }

  .fork::before {
    inset-inline-start: 50%;
    bottom: 100%;
    height: 0.8rem;
    border-inline-start: 1px solid var(--muted-foreground);
  }

  code {
    font-family: var(--font-mono);
    font-weight: 500;
  }

  .site {
    display: grid;
    align-content: start;
    gap: 0.15rem;
    padding-inline: 0.2rem;
  }

  .result {
    justify-content: center;
    margin-top: 0.15rem;
    gap: 0.25rem;
    color: var(--primary);
  }

  .different .result {
    color: var(--muted-foreground);
  }

  .result :global(svg) {
    width: 1rem;
    height: 1rem;
    color: inherit;
    stroke-width: 2.25;
  }

  @container (max-width: 23rem) {
    .source {
      flex-direction: column;
      gap: 0.25rem;
      text-align: center;
    }

    .alternative {
      padding-inline-start: 0;
      text-align: center;
    }

    .site small {
      min-height: 2.8em;
      align-content: end;
    }
  }
</style>
