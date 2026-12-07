<script lang="ts">
  import { PictogramKind } from './pictogram-kind'

  let { kind, label = '', extension = false }: {
    kind: PictogramKind
    label?: string
    extension?: boolean
  } = $props()
  const paint = $props.id()
</script>

<svg
  class="vault-art"
  data-art={kind}
  viewBox="0 0 128 92"
  fill="none"
  {...label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true }}
>
  <defs>
    <linearGradient id={paint + '-metal'} x1="0" y1="0" x2="1" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="var(--art-metal-hi)" /><stop offset="1" stop-color="var(--art-metal-lo)" />
    </linearGradient>
    <linearGradient id={paint + '-glass'} x1="0" y1="0" x2=".8" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="var(--art-glass-hi)" /><stop offset="1" stop-color="var(--art-glass-lo)" />
    </linearGradient>
    <linearGradient id={paint + '-cloud'} x1="0" y1=".1" x2=".8" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="var(--art-cloud-hi)" /><stop offset="1" stop-color="var(--art-cloud-lo)" />
    </linearGradient>
  </defs>
  {#if kind === PictogramKind.Device}
    <!-- A screen containing an encrypted item, above the folded laptop base. -->
    <ellipse cx="64" cy="81" rx="50" ry="5" fill="var(--art-shadow)" />
    <path d="M25 19a7 7 0 0 1 7-7h66a7 7 0 0 1 7 7v48H25z" fill={'url(#' + paint + '-metal)'} />
    <rect x="30" y="18" width="70" height="44" rx="3" fill={'url(#' + paint + '-glass)'} />
    <path d="M30 52c15-1 23-16 38-18 13-2 23 3 32-7v35H30z" fill="var(--art-screen-shade)" />
    <path d="M11 71l15-6h77l15 6c-2 4-5 6-11 6H22c-5 0-9-2-11-6z" fill={'url(#' + paint + '-metal)'} />
    <path d="M50 66h27l-3 3H53z" fill="var(--art-screen-shade)" />
    <path fill-rule="evenodd" d="M59 36v-4a6 6 0 0 1 12 0v4h1.4a2.6 2.6 0 0 1 2.6 2.6v12.8a2.6 2.6 0 0 1-2.6 2.6H57.6a2.6 2.6 0 0 1-2.6-2.6V38.6a2.6 2.6 0 0 1 2.6-2.6zm3 0h6v-4a3 3 0 0 0-6 0zm3 5a2.4 2.4 0 0 0-1 4.6V48h2v-2.4a2.4 2.4 0 0 0-1-4.6z" fill="#f7faff" />
  {:else if kind === PictogramKind.Cloud}
    <!-- The folded stack beneath the cloud is the encrypted copy. -->
    <ellipse cx="64" cy="79" rx="44" ry="5" fill="var(--art-shadow)" />
    <path d="m29 60 51-10 20 6-51 11z" fill="var(--art-metal-hi)" />
    <path d="m29 60 20 7 51-11v6L49 73l-20-7z" fill="var(--art-metal-lo)" />
    <path d="m35 68 14 5 43-9v4l-43 9-14-5z" fill="var(--art-metal-hi)" />
    <path d="M34 55a16 16 0 0 1-1-32 20 20 0 0 1 36-8 22 22 0 0 1 34 15 13 13 0 0 1-1 25z" fill={'url(#' + paint + '-cloud)'} />
    <path d="M22 43c8 7 20 8 29 5 16-6 26-1 37-7 6-3 11-7 15-11a13 13 0 0 1-1 25H34c-5 0-9-2-12-5z" fill="var(--art-cloud-shade)" />
    <path fill-rule="evenodd" d="M66 27a7 7 0 1 0-6.5 10.6l-1.1 5h7.4l-1.1-5a7 7 0 0 0 1.3-10.6z" fill="var(--art-on-cloud)" />
  {:else if kind === PictogramKind.Participants}
    <ellipse cx="64" cy="78" rx="45" ry="5" fill="var(--art-shadow)" />
    <circle cx="42" cy="37" r="11" fill="var(--art-metal-hi)" />
    <path d="M20 64c0-13 9-20 22-20s22 7 22 20v5H20z" fill="var(--art-metal-lo)" />
    <circle cx="87" cy="36" r="11" fill="var(--art-cloud-hi)" />
    <path d="M66 64c0-13 9-20 21-20s22 7 22 20v5H66z" fill="var(--art-cloud-lo)" />
    <circle cx="65" cy="27" r="14" fill={'url(#' + paint + '-glass)'} />
    <path d="M40 68c0-16 8-26 25-26s25 10 25 26v7H40z" fill={'url(#' + paint + '-glass)'} />
    <path d="m57 57 6 5 10-12 3 3-13 15-9-8z" fill="#eff7f3" />
  {:else if kind === PictogramKind.Vault}
    <ellipse cx="63" cy="79" rx="42" ry="5" fill="var(--art-shadow)" />
    <path d="m26 24 11-9h61a7 7 0 0 1 7 7v39l-11 12z" fill="var(--art-metal-hi)" />
    <rect x="25" y="24" width="70" height="49" rx="6" fill={'url(#' + paint + '-metal)'} />
    <rect x="31" y="30" width="56" height="35" rx="4" fill={'url(#' + paint + '-glass)'} />
    <circle cx="58" cy="48" r="9" fill="var(--art-cloud-hi)" />
    <circle cx="58" cy="48" r="3" fill="var(--art-metal-lo)" />
    <path d="m61 45 7-6 2 2-7 7z" fill="#eff5f8" />
    <path d="M76 39h4v16h-4z" fill="var(--art-cloud-hi)" />
  {:else}
    <ellipse cx="65" cy="81" rx="46" ry="5" fill="var(--art-shadow)" />
    {#if kind === PictogramKind.ApprovedDevices}
      <rect x="18" y="17" width="72" height="48" rx="6" fill={'url(#' + paint + '-metal)'} />
      <rect x="23" y="22" width="62" height="36" rx="3" fill={'url(#' + paint + '-glass)'} />
      <path d="M23 52c12-1 20-11 31-12 11-2 18 3 31-8v26H23z" fill="var(--art-screen-shade)" />
      <path d="M45 64h17l2 8H43zM34 71h40l4 4H30z" fill="var(--art-metal-lo)" />
      {#if extension}
        <path d="M39 35h6v-2a3 3 0 0 1 6 0v2h6v5h2a3 3 0 0 1 0 6h-2v5h-6v-2a3 3 0 0 0-6 0v2h-6z" fill="#eef4fa" />
      {/if}
      <rect x="77" y="33" width="27" height="44" rx="6" fill="var(--art-metal-hi)" />
      <rect x="80" y="36" width="21" height="36" rx="4" fill={'url(#' + paint + '-glass)'} />
      <path d="m84 54 4 4 8-9 2 2-10 11-6-6z" fill="#eff7f3" />
    {:else}
      <rect x="16" y="14" width="95" height="60" rx="8" fill={'url(#' + paint + '-metal)'} />
      <path d="M23 28h81v36a4 4 0 0 1-4 4H27a4 4 0 0 1-4-4z" fill={'url(#' + paint + '-glass)'} />
      <path d="M29 18h30a3 3 0 0 1 3 3v4H26v-4a3 3 0 0 1 3-3z" fill="var(--art-metal-lo)" />
      <path d="M49 40h9v-3a4 4 0 1 1 8 0v3h9v7h3a4 4 0 1 1 0 8h-3v7h-9v-3a4 4 0 0 0-8 0v3h-9z" fill="#edf3fa" />
    {/if}
  {/if}
</svg>

<style>
  .vault-art {
    --art-metal-hi: light-dark(#b0bdc5, #c5d1d7);
    --art-metal-lo: light-dark(#586570, #82909b);
    --art-glass-hi: light-dark(#819cad, #9ab2be);
    --art-glass-lo: light-dark(#4b6478, #536e83);
    --art-screen-shade: #253b5040;
    --art-cloud-hi: light-dark(#b3c7cf, #c3d4d9);
    --art-cloud-lo: light-dark(#829ca9, #89a6b2);
    --art-cloud-shade: #4e6d7f28;
    --art-on-cloud: #516d7c;
    --art-shadow: light-dark(#23435915, #0005);
    display: block;
    width: var(--pictogram-width, 5rem);
    max-width: 100%;
    height: auto;
  }
</style>
