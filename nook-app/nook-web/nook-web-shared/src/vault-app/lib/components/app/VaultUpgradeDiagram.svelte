<script lang="ts">
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  let { t }: { t: (key: I18nKey) => string } = $props()
</script>

{#snippet application()}
  <svg viewBox="0 0 26 26" class="object" aria-hidden="true">
    <rect x="2" y="3" width="22" height="20" rx="2" fill="var(--card)" />
    <path d="M2 9h22M5 6h1m2 0h1M9 19v-7l7 7v-7" />
  </svg>
{/snippet}
{#snippet vault()}
  <svg viewBox="0 0 26 26" class="object" aria-hidden="true">
    <rect x="2" y="3" width="21" height="19" rx="2" fill="var(--card)" />
    <rect x="5" y="6" width="15" height="13" rx="1" />
    <circle cx="11" cy="12.5" r="3" />
    <path d="M11 10v2.5l2 1M18 9v2m0 3v2M5 23v1m15-1v1" />
  </svg>
{/snippet}

<figure class="border-t border-border py-3">
  <figcaption class="mb-3 text-xs font-semibold text-muted-foreground">
    {t(K.CompatibilityDiagramTitle)}
  </figcaption>
  <div
    role="img"
    aria-label={t(K.CompatibilityDiagramDescription)}
    class="diagram"
  >
    <div class="pair original">
      <span class="object-label"
        >{@render application()}{t(K.CompatibilityDiagramOlder)}</span
      >
      <span class="arrow" aria-hidden="true"></span>
      <span class="object-label"
        >{@render vault()}{t(K.CompatibilityDiagramOriginal)}</span
      >
    </div>
    <div class="pair attempt">
      <span class="object-label"
        >{@render application()}{t(K.CompatibilityDiagramNewer)}</span
      >
      <span class="arrow" aria-hidden="true"></span>
      <span class="operation">{t(K.CompatibilityDiagramCopy)}</span>
    </div>
    <div class="outcomes">
      <div class="outcome">
        <span class="condition">{t(K.CompatibilityDiagramPassed)}</span>
        <span class="arrow" aria-hidden="true"></span>
        <span>{@render vault()}{t(K.CompatibilityDiagramActive)}</span>
      </div>
      <div class="outcome failure">
        <span class="condition">{t(K.CompatibilityDiagramFailed)}</span>
        <span class="arrow" aria-hidden="true"></span>
        <span>{t(K.CompatibilityDiagramRecover)}</span>
      </div>
    </div>
    <span class="return" aria-hidden="true"></span>
  </div>
</figure>

<style>
  .diagram {
    --gutter: 16px;
    --line: var(--muted-foreground);
    position: relative;
    padding-left: var(--gutter);
    color: var(--foreground);
    font-size: 0.8125rem;
    line-height: 1.25;
  }
  .pair,
  .outcome {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 18px minmax(0, 1.65fr);
    align-items: center;
    column-gap: 7px;
    min-height: 42px;
  }
  .original {
    border-bottom: 1px solid var(--border);
    padding-bottom: 5px;
  }
  .attempt {
    padding-top: 5px;
  }
  .object-label,
  .outcome > span:last-child {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .object-label {
    font-weight: 600;
  }
  .object {
    height: 24px;
    width: 24px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.45;
  }
  .arrow {
    height: 1px;
    background: var(--line);
    position: relative;
  }
  .arrow::after,
  .return::after {
    content: '';
    position: absolute;
    right: 1px;
    top: -2px;
    width: 5px;
    height: 5px;
    border-top: 1px solid var(--line);
    border-right: 1px solid var(--line);
    transform: rotate(45deg);
  }
  .operation {
    justify-self: start;
    border: 1px solid var(--border);
    background: var(--secondary);
    padding: 4px 7px;
    font-weight: 600;
  }
  .outcomes {
    position: relative;
    padding-top: 7px;
  }
  .outcomes::before {
    content: '';
    position: absolute;
    top: 0;
    left: 9px;
    right: 50%;
    height: 7px;
    border-bottom: 1px solid var(--line);
    border-right: 1px solid var(--line);
    border-bottom-left-radius: 3px;
  }
  .outcome {
    position: relative;
    padding-left: 19px;
    grid-template-columns: minmax(0, 0.9fr) 14px minmax(0, 1.8fr);
    min-height: 40px;
  }
  .condition {
    font-weight: 600;
  }
  .outcome::before {
    content: '';
    position: absolute;
    left: 9px;
    top: 0;
    height: 100%;
    border-left: 1px solid var(--line);
  }
  .outcome::after {
    content: '';
    position: absolute;
    left: 9px;
    top: 50%;
    width: 6px;
    border-top: 1px solid var(--line);
  }
  .failure::before {
    height: 50%;
  }
  .outcome .object {
    width: 18px;
    height: 18px;
  }
  .return {
    position: absolute;
    left: 0;
    top: 18px;
    bottom: 20px;
    width: 13px;
    border: 1px dashed var(--line);
    border-right: 0;
    border-radius: 4px 0 0 4px;
  }
  .return::before {
    content: '';
    position: absolute;
    left: 100%;
    bottom: -1px;
    width: 12px;
    border-bottom: 1px dashed var(--line);
  }
  .return::after {
    right: 0;
    top: -3px;
  }
  @media (max-width: 420px) {
    .pair,
    .outcome {
      column-gap: 4px;
    }
    .object-label {
      gap: 3px;
    }
    .pair {
      grid-template-columns: minmax(0, 1fr) 12px minmax(0, 1.3fr);
    }
    .outcome {
      grid-template-columns: minmax(0, 0.95fr) 10px minmax(0, 1.55fr);
      min-height: 46px;
    }
    .return {
      bottom: 23px;
    }
    .outcome .object {
      display: none;
    }
  }
</style>
