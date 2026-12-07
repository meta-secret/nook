<script lang="ts">
  import { PictogramKind } from './pictogram-kind'

  let {
    kind,
    label = '',
    extension = false,
  }: {
    kind: PictogramKind
    label?: string
    extension?: boolean
  } = $props()
</script>

<svg
  class="vault-art"
  data-art={kind}
  viewBox="0 0 128 92"
  fill="none"
  {...label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true }}
>
  {#if kind === PictogramKind.Device}
    <rect x="23" y="14" width="82" height="48" rx="8" fill="var(--art-body)" />
    <path
      fill="var(--art-ink)"
      fill-rule="evenodd"
      d="M57 33v-4a7 7 0 0 1 14 0v4h1a3 3 0 0 1 3 3v13a3 3 0 0 1-3 3H56a3 3 0 0 1-3-3V36a3 3 0 0 1 3-3zm3 0h8v-4a4 4 0 0 0-8 0zm4 6a2.6 2.6 0 0 0-1 5v3h2v-3a2.6 2.6 0 0 0-1-5z"
    />
    <path d="M20 67h88l9 5a6 6 0 0 1-6 4H17a6 6 0 0 1-6-4z" fill="var(--art-ink)" />
  {:else if kind === PictogramKind.Cloud}
    <rect x="33" y="56" width="62" height="15" rx="5" fill="var(--art-body)" />
    <rect x="41" y="74" width="46" height="5" rx="2.5" fill="var(--art-body)" />
    <path
      d="M37 52a16 16 0 1 1-1-32 20 20 0 0 1 34-6 20 20 0 0 1 29 16 11 11 0 1 1 0 22z"
      fill="var(--art-ink)"
    />
    <path d="M69 29a6 6 0 1 0-8 5.7l-1 6.3h8l-1-6.3a6 6 0 0 0 2-5.7z" fill="var(--art-fill)" />
  {:else if kind === PictogramKind.Participants}
    <g fill="var(--art-body)">
      <circle cx="38" cy="39" r="9" />
      <path d="M20 66c0-12 7-18 18-18s18 6 18 18v3H20z" />
      <circle cx="90" cy="39" r="9" />
      <path d="M72 66c0-12 7-18 18-18s18 6 18 18v3H72z" />
    </g>
    <circle cx="64" cy="26" r="13" fill="var(--art-ink)" />
    <path d="M41 66c0-13 8-23 23-23s23 10 23 23v9H41z" fill="var(--art-ink)" />
    <path d="m54 57 6 5 10-11 3 3-13 15-9-8z" fill="var(--art-fill)" />
  {:else if kind === PictogramKind.Vault}
    <rect x="24" y="17" width="80" height="54" rx="9" fill="var(--art-body)" />
    <g fill="var(--art-ink)">
      <circle cx="54" cy="44" r="12" />
      <rect x="79" y="33" width="6" height="22" rx="3" />
      <rect x="33" y="74" width="12" height="5" rx="2.5" />
      <rect x="83" y="74" width="12" height="5" rx="2.5" />
    </g>
    <path d="m52 42 7-6 3 3-7 7a3 3 0 1 1-3-4z" fill="var(--art-fill)" />
  {:else if kind === PictogramKind.ApprovedDevices}
    <rect x="15" y="16" width="76" height="48" rx="7" fill="var(--art-body)" />
    <path d="M47 64h14v6h12a3 3 0 0 1 0 6H35a3 3 0 1 1 0-6h12z" fill="var(--art-ink)" />
    {#if extension}
      <path
        d="M38 33h6v-2a3 3 0 0 1 6 0v2h6v5h2a3 3 0 0 1 0 6h-2v5h-6v-2a3 3 0 0 0-6 0v2h-6z"
        fill="var(--art-ink)"
      />
    {/if}
    <rect x="79" y="33" width="29" height="45" rx="6" fill="var(--art-ink)" />
    <path d="m85 55 5 5 10-12 3 3-13 15-8-8z" fill="var(--art-fill)" />
  {:else}
    <rect x="17" y="16" width="94" height="58" rx="8" fill="var(--art-body)" />
    <rect x="25" y="23" width="28" height="5" rx="2.5" fill="var(--art-ink)" />
    <path
      d="M47 39h10v-3a4 4 0 0 1 8 0v3h10v7h3a4 4 0 0 1 0 8h-3v9H65v-3a4 4 0 0 0-8 0v3H47z"
      fill="var(--art-ink)"
    />
  {/if}
</svg>

<style>
  .vault-art {
    --art-fill: var(--jade-fill);
    --art-ink: var(--jade-ink);
    --art-body: color-mix(in srgb, var(--art-ink) 34%, var(--art-fill));
    display: block;
    width: var(--pictogram-width, 5rem);
    max-width: 100%;
    height: auto;
  }

  .vault-art:is([data-art='cloud'], [data-art='vault']) {
    --art-fill: var(--honey-fill);
    --art-ink: var(--honey-ink);
  }

  .vault-art:is([data-art='approved-devices'], [data-art='extension'], [data-art='participants']) {
    --art-fill: var(--iris-fill);
    --art-ink: var(--iris-ink);
  }

  @media (forced-colors: active) {
    .vault-art {
      forced-color-adjust: none;
      --art-body: color-mix(in srgb, CanvasText 48%, Canvas);
    }
  }
</style>
