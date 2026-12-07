<script lang="ts">
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  let { t }: { t: (key: I18nKey) => string } = $props()
</script>

{#snippet vaultFace()}
  <rect x="1" y="2" width="27" height="25" rx="3" fill="var(--card)" />
  <rect x="5" y="6" width="19" height="17" rx="1.5" />
  <circle cx="13" cy="14.5" r="3.8" />
  <path d="M13 11v3.5l2.6 1.6M21 10v2m0 5v2M5 28v1m18-1v1" />
{/snippet}

<figure class="border-t border-border py-3">
  <figcaption class="mb-2 text-xs font-semibold text-muted-foreground">
    {t(K.CompatibilityDiagramTitle)}
  </figcaption>
  <div
    role="img"
    aria-label={t(K.CompatibilityDiagramDescription)}
    class="diagram"
  >
    <svg
      class="vaults"
      width="59"
      height="82"
      viewBox="0 0 59 82"
      fill="none"
      stroke="currentColor"
      stroke-width="1.5"
      aria-hidden="true"
    >
      <path d="M14.5 27v25a9 9 0 0 0 9 9H33" stroke="var(--muted-foreground)" />
      <path d="m28 57 4 4-4 4" stroke="var(--muted-foreground)" />
      <g transform="translate(0 4)">{@render vaultFace()}</g>
      <g transform="translate(31 47)">{@render vaultFace()}</g>
    </svg>
    <span class="row-label">{t(K.CompatibilityDiagramOriginal)}</span>
    <span class="rail" aria-hidden="true"></span>
    <span class="result">{t(K.CompatibilityDiagramKept)}</span>
    <span class="row-label">{t(K.CompatibilityDiagramCopy)}</span>
    <span class="rail verified" aria-hidden="true">
      <svg width="17" height="17" viewBox="0 0 17 17" fill="none">
        <path
          d="m8.5 1 7.5 7.5L8.5 16 1 8.5Z"
          fill="var(--card)"
          stroke="currentColor"
        />
        <path d="m5.5 8.5 2 2 4-4" stroke="currentColor" stroke-width="1.5" />
      </svg>
    </span>
    <span class="result">{t(K.CompatibilityDiagramActive)}</span>
  </div>
</figure>

<style>
  .diagram {
    display: grid;
    grid-template-columns: 59px minmax(0, auto) minmax(25px, 1fr) minmax(
        0,
        11rem
      );
    grid-template-rows: repeat(2, minmax(42px, auto));
    align-items: center;
    column-gap: 0.375rem;
    font-size: 0.8125rem;
    line-height: 1.25;
  }
  .vaults {
    grid-row: span 2;
    justify-self: start;
  }
  .row-label {
    font-weight: 600;
  }
  .result {
    color: var(--muted-foreground);
  }
  .rail {
    position: relative;
    height: 1px;
    background: var(--muted-foreground);
  }
  .rail::after {
    content: '';
    position: absolute;
    right: 1px;
    top: -2px;
    width: 5px;
    height: 5px;
    border-top: 1px solid var(--muted-foreground);
    border-right: 1px solid var(--muted-foreground);
    transform: rotate(45deg);
  }
  .verified::before {
    content: '';
    position: absolute;
    left: 0;
    width: 34%;
    border-top: 1px dashed var(--muted-foreground);
    background: var(--card);
  }
  .verified svg {
    position: absolute;
    top: -8px;
    left: calc(34% - 8px);
    color: var(--ring);
  }
  @media (max-width: 480px) {
    .diagram {
      grid-template-columns: 59px minmax(min-content, 0.85fr) minmax(
          22px,
          0.25fr
        ) minmax(0, 1.25fr);
    }
  }
</style>
