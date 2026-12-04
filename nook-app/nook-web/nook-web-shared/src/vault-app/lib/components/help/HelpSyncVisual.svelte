<script lang="ts">
  import {
    Check,
    ChevronRight,
    FileCheck2,
    FileLock2,
    LockKeyhole,
  } from '@lucide/svelte'
  import { HelpArticleId, type HelpArticle } from '$lib/content/help'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceLocations from '../login/DeviceLocations.svelte'
  import VaultPictogram from '../login/VaultPictogram.svelte'
  import { PictogramKind } from '../login/pictogram-kind'

  let { vault, article }: { vault: VaultState; article: HelpArticle } = $props()
</script>

{#snippet arrow(back = false)}
  <span class="arrow" class:back aria-hidden="true"></span>
{/snippet}

{#if article.visual.id === HelpArticleId.Sync}
  <DeviceLocations {vault} compact />
{:else if article.visual.id === HelpArticleId.Invite}
  <div class="diagram channels">
    <span>{article.visual.labels.separateChannels}</span>
    <div class="fork" aria-hidden="true"></div>
    <div class="split">
      <div class="channel">
        <svg
          class="code"
          viewBox="0 0 52 52"
          fill="none"
          stroke="currentColor"
          aria-hidden="true"
        >
          <path
            d="M2 13V2H13M39 2H50V13M50 39V50H39M13 50H2V39"
            stroke-width="2"
          />
          <path
            d="M10 10h10v10H10ZM32 10h10v10H32ZM10 32h10v10H10Z"
            stroke-width="4"
          />
          <path
            d="M26 8v8m0 4v6h-8m-4 0H8m34 0h-8v8h-8v10m8-4v4m8-12v10"
            stroke-width="3.5"
          />
        </svg>
        <span>{article.visual.labels.inviteLink}</span>
      </div>
      <div class="channel">
        <svg
          class="words"
          viewBox="0 0 80 52"
          fill="none"
          stroke="currentColor"
          stroke-linecap="round"
          aria-hidden="true"
        >
          <path
            d="M5 14H25M5 24H37M5 34H20M5 44H30"
            stroke-width="4"
            stroke-dasharray="0 6"
          />
          <path d="M43 44L59 28M48 39L53 44M53 34L57 38" stroke-width="3" />
          <circle cx="66" cy="21" r="10" stroke-width="3" />
        </svg>
        <span>{article.visual.labels.inviteWords}</span>
      </div>
    </div>
  </div>
{:else if article.visual.id === HelpArticleId.Join}
  <div class="diagram exchange">
    <div class="endpoint">
      <VaultPictogram kind={PictogramKind.Device} />
      <span>{article.visual.labels.requestDevice}</span>
    </div>
    <div class="directions">
      <span>{article.visual.labels.request}</span>
      {@render arrow()}
      {@render arrow(true)}
      <span>{article.visual.labels.approve}</span>
    </div>
    <div class="endpoint">
      <VaultPictogram kind={PictogramKind.Device} />
      <span>{article.visual.labels.approvingDevice}</span>
    </div>
    <span class="return"
      ><Check aria-hidden="true" size={15} />{article.visual.labels
        .checkAccess}</span
    >
  </div>
{:else if article.visual.id === HelpArticleId.Receive}
  <div class="diagram sequence">
    <div class="route" aria-hidden="true">
      <span>04</span>
      {@render arrow()}
      <span>05</span>
    </div>
    <div class="connect">
      <span>{article.visual.labels.openLink}</span>
      <ChevronRight aria-hidden="true" size={15} />
      <span>{article.visual.labels.enterWords}</span>
    </div>
    <span>{article.visual.labels.syncVault}</span>
  </div>
{:else if article.visual.id === HelpArticleId.Conflicts}
  <div class="diagram versions">
    <svg
      viewBox="0 0 360 96"
      fill="none"
      stroke="currentColor"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <g stroke-width="2">
        <path
          d="M76 48H98C115 48 115 22 132 22H161M199 22H228C245 22 245 48 262 48H281L275 42M281 48L275 54"
        />
        <path
          d="M98 48C115 48 115 74 132 74H161"
          opacity=".52"
          stroke-dasharray="1 5"
        />
      </g>
      <g stroke-width="3.4" stroke-dasharray="0 5">
        <rect x="44" y="27" width="32" height="42" rx="4" />
        <rect x="166" y="4" width="28" height="36" rx="4" />
        <rect x="166" y="56" width="28" height="36" rx="4" opacity=".52" />
        <rect x="284" y="27" width="32" height="42" rx="4" />
      </g>
      <g stroke-width="2.7">
        <path
          d="M53 42H67M53 49H64M53 56H60M173 16H186M173 22H181M173 28H187"
        />
        <path d="M173 68H186M173 74H187M173 80H181" opacity=".52" />
        <path d="M292 48L298 54L308 42" stroke-width="3.5" />
      </g>
    </svg>
    <div class="labels">
      <span>{article.visual.labels.original}</span>
      <span>{article.visual.labels.edits}</span>
      <span>{article.visual.labels.keepOne}</span>
    </div>
  </div>
{:else if article.visual.id === HelpArticleId.Technical}
  <div class="diagram transfer">
    <div class="boundary" aria-hidden="true">
      <FileLock2 size={34} strokeWidth={1.6} />
      {@render arrow()}
      <div class="encrypted">
        <VaultPictogram kind={PictogramKind.Cloud} />
        <LockKeyhole size={16} />
      </div>
      {@render arrow()}
      <FileCheck2 size={34} strokeWidth={1.6} />
    </div>
    <div class="labels">
      <span>{article.visual.labels.encryptHere}</span>
      <span>{article.visual.labels.signedChanges}</span>
      <span>{article.visual.labels.verifyHere}</span>
    </div>
  </div>
{/if}

<style>
  .diagram {
    --dot-pitch: clamp(2.2px, 0.7cqi, 3px);
    max-width: 28rem;
    margin-inline: auto;
    color: var(--primary);
    text-align: center;
    font-size: 0.8125rem;
    font-weight: 600;
    line-height: 1.35;
    text-wrap: balance;
    overflow-wrap: anywhere;
  }
  .diagram span {
    color: var(--foreground);
  }
  .diagram .arrow {
    display: block;
    position: relative;
    width: 100%;
    color: var(--muted-foreground);
    border-block-start: 2px dotted;
  }
  .arrow::after {
    content: '';
    position: absolute;
    width: 7px;
    aspect-ratio: 1;
    inset: -4.5px 0 auto auto;
    border-block-start: 1.5px solid;
    border-inline-end: 1.5px solid;
    transform: rotate(45deg);
  }
  .arrow.back {
    transform: rotate(180deg);
  }
  .split,
  .labels,
  .sequence,
  .exchange {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .labels {
    margin-top: 0.65rem;
    column-gap: 0.35rem;
  }
  .channels {
    max-width: 22rem;
  }
  .fork {
    position: relative;
    width: 50%;
    height: 12px;
    border: 2px dotted var(--muted-foreground);
    border-bottom: none;
    margin: 17px auto 7px;
  }
  .fork::before {
    content: '';
    position: absolute;
    border-left: 2px dotted var(--muted-foreground);
    height: 12px;
    left: calc(50% - 1px);
    bottom: 100%;
  }
  .split {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .channel,
  .endpoint,
  .directions {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
  }
  .code,
  .words {
    height: clamp(38px, 12cqi, 52px);
  }
  .exchange {
    grid-template-columns: 1fr 1.3fr 1fr;
    align-items: center;
  }
  .directions {
    gap: 0.7rem;
    align-self: start;
    padding-inline: 0.25rem;
    color: var(--muted-foreground);
  }
  .directions span {
    color: inherit;
    font-weight: 500;
  }
  .exchange .return {
    display: flex;
    gap: 0.25rem;
    justify-content: center;
    align-items: center;
    font-weight: 500;
    margin-top: 0.25rem;
    color: var(--primary);
  }
  .return :global(svg) {
    flex-shrink: 0;
  }
  .sequence {
    align-items: start;
    row-gap: 0.7rem;
  }
  .route {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-inline: calc(16.6667% - 18px);
  }
  .route span:not(.arrow) {
    display: grid;
    place-items: center;
    flex: none;
    width: 36px;
    aspect-ratio: 1;
    border-radius: 50%;
    border: 1px solid var(--primary);
    font-family: var(--font-mono);
    color: var(--primary);
  }
  .connect {
    grid-column: span 2;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    padding-right: 0.35rem;
  }
  .versions :global(svg) {
    width: 100%;
  }
  .boundary {
    --dot-pitch: clamp(3px, 0.87cqi, 4px);
    --cloud-width: calc(17 * var(--dot-pitch));
    display: grid;
    grid-template-columns: 34px 1fr var(--cloud-width) 1fr 34px;
    align-items: center;
    gap: 0.5rem;
    margin-inline: calc(16.6667% - 17px);
    min-height: 3.5rem;
    position: relative;
  }
  .boundary::before,
  .boundary::after {
    content: '';
    position: absolute;
    height: 100%;
    border-left: 1px dashed var(--border);
    left: calc(25% + 8.5px);
  }
  .boundary::after {
    left: auto;
    right: calc(25% + 8.5px);
  }
  .encrypted {
    display: grid;
    place-items: center;
  }
  .encrypted :global(svg) {
    grid-area: 1 / 1;
  }
  .encrypted :global(svg:last-child) {
    margin-top: 6px;
  }
  @container (width < 24rem) {
    .exchange {
      grid-template-columns: 1fr 1fr;
      row-gap: 0.5rem;
    }
    .endpoint {
      display: contents;
    }
    .endpoint :global(svg) {
      grid-area: 1 / 1;
      justify-self: start;
      margin-inline: 10%;
    }
    .endpoint:nth-child(3) :global(svg) {
      grid-column: 2;
      justify-self: end;
    }
    .endpoint span {
      grid-row: 2;
      align-self: start;
      padding-inline: 0.25rem;
    }
    .directions {
      grid-area: 1 / 1 / 2 / -1;
      margin-inline: 20%;
    }
    .exchange .return {
      grid-column: 1/-1;
      margin: 0;
    }
    .sequence {
      grid-template-columns: 36px 1fr;
      align-items: center;
      column-gap: 1rem;
      max-width: 15rem;
      text-align: left;
    }
    .route {
      grid-area: 1 / 1 / 3 / 2;
      margin: 0;
      flex-direction: column;
      gap: 6px;
    }
    .route .arrow,
    .boundary .arrow {
      width: 18px;
      margin-block: 8px;
      transform: rotate(90deg);
    }
    .connect {
      grid-column: 2;
      display: flex;
      flex-direction: column;
      align-items: start;
    }
    .connect :global(svg) {
      transform: rotate(90deg);
    }
    .transfer {
      display: grid;
      grid-template-columns: 52px 1fr;
      gap: 0 1.25rem;
      max-width: 15rem;
    }
    .boundary,
    .transfer .labels {
      margin: 0;
      grid-template-columns: 1fr;
      row-gap: 0.25rem;
      align-items: center;
    }
    .boundary {
      justify-items: center;
    }
    .boundary::before,
    .boundary::after {
      display: none;
    }
    .transfer .labels {
      text-align: left;
      grid-template-rows: repeat(3, 1fr);
      row-gap: 1.5rem;
    }
  }
</style>
