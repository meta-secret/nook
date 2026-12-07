<script lang="ts">
  let { passkey }: { passkey: boolean } = $props()
</script>

<svg viewBox="0 0 180 148" width="100%" height="100%" aria-hidden="true" focusable="false">
  {#if passkey}
    <path
      transform="rotate(-25 90 73)"
      fill="var(--jade-ink)"
      fill-rule="evenodd"
      d="M61 49a25 25 0 1 0 17 43l13 1v-7h8v7h11v-7h10v7h13l12-9V69H82a25 25 0 0 0-21-20zm-7 18a7 7 0 1 1 0 14 7 7 0 0 1 0-14z"
    />
  {:else}
    <path d="M64 47V34a24 24 0 0 1 48 0v13h-9V34a15 15 0 0 0-30 0v13z" fill="var(--iris-ink)" />
    <rect x="51" y="40" width="75" height="67" rx="12" fill="var(--iris-body)" />
    <g fill="var(--iris-ink)">
      <circle cx="72" cy="59" r="4" /><circle cx="89" cy="59" r="4" /><circle cx="106" cy="59" r="4" />
      <circle cx="72" cy="74" r="4" /><circle cx="89" cy="74" r="4" /><circle cx="106" cy="74" r="4" />
      <circle cx="72" cy="89" r="4" /><circle cx="89" cy="89" r="4" /><circle cx="106" cy="89" r="4" />
    </g>
  {/if}
</svg>

<style>
  svg {
    --iris-body: color-mix(in srgb, var(--iris-ink) 34%, var(--iris-fill));
  }

  @media (forced-colors: active) {
    svg {
      forced-color-adjust: none;
    }
  }
</style>
