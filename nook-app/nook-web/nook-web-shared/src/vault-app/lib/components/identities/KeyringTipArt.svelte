<script lang="ts">
  let { passkey }: { passkey: boolean } = $props()
  const paint = $props.id()
</script>

<svg viewBox="0 0 180 148" width="100%" height="100%" aria-hidden="true" focusable="false">
  <defs>
    <linearGradient id={paint} x1="0" y1="0" x2="1" y2="1" gradientUnits="objectBoundingBox">
      <stop stop-color="var(--metal-hi)" /><stop offset="1" stop-color="var(--metal-lo)" />
    </linearGradient>
  </defs>
  <ellipse cx="88" cy="112" rx="53" ry="6" fill="var(--shade)" />
  {#if passkey}
    <g transform="rotate(-27 90 73)">
      <path fill-rule="evenodd" d="M61 49a25 25 0 1 0 17 43l13 1v-7h8v7h11v-7h10v7h13l12-9V69H82a25 25 0 0 0-21-20zm-7 18a7 7 0 1 1 0 14 7 7 0 0 1 0-14z" fill={'url(#' + paint + ')'} />
      <path d="M86 75h45l7 3H86z" fill="var(--glint)" />
    </g>
  {:else}
    <path d="M64 45V34a24 24 0 0 1 48 0v13h-9V34a15 15 0 0 0-30 0v11z" fill="var(--metal-hi)" />
    <rect x="51" y="40" width="75" height="67" rx="17" fill={'url(#' + paint + ')'} />
    <g fill="var(--glint)">
      <circle cx="72" cy="60" r="4" /><circle cx="89" cy="60" r="4" /><circle cx="106" cy="60" r="4" />
      <circle cx="72" cy="75" r="4" /><circle cx="89" cy="75" r="4" /><circle cx="106" cy="75" r="4" />
      <circle cx="72" cy="90" r="4" /><circle cx="89" cy="90" r="4" /><circle cx="106" cy="90" r="4" />
    </g>
  {/if}
</svg>

<style>
  svg {
    --metal-hi: light-dark(#bacad0, #c4d2d9);
    --metal-lo: light-dark(#597488, #6e889a);
    --glint: #eef5f7;
    --shade: light-dark(#2c435513, #0004);
  }
</style>
