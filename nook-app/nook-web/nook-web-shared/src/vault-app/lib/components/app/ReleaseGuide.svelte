<script lang="ts">
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  let { t }: { t: (key: I18nKey) => string } = $props()
</script>

<section
  aria-labelledby="compatibility-heading"
  class="mb-5 border border-border bg-card px-4 py-3"
>
  <h2 id="compatibility-heading" class="text-base font-semibold">
    {t(K.CompatibilityTitle)}
  </h2>
  <svg
    role="img"
    aria-label={t(K.CompatibilityDiagramSummary)}
    viewBox="0 0 302 148"
    class="mt-2 block w-full max-w-96"
  >
    <g
      stroke="currentColor"
      fill="none"
      stroke-linecap="round"
      class="text-muted-foreground"
    >
      <path d="M5 25v60q0 4 4 4h5 M5 48h9 M47 91v24q0 4 4 4h5" />
    </g>
    <g fill="currentColor" font-size="14">
      <text y="16" font-weight="600">{t(K.CompatibilityDiagramQuestion)}</text>
      <text x="19" y="52" class="fill-muted-foreground"
        >{t(K.CompatibilityDiagramYes)}</text
      >
      <text x="48" y="52">{t(K.CompatibilityDiagramLatest)}</text>
      <text x="19" y="93" class="fill-muted-foreground"
        >{t(K.CompatibilityDiagramNo)}</text
      >
      <text x="48" y="93">{t(K.CompatibilityDiagramReader)}</text>
      <text x="61" y="123" font-size="13"
        >{t(K.CompatibilityDiagramUpgrade)}</text
      >
      <text x="61" y="143" font-size="13" class="fill-muted-foreground"
        >{t(K.CompatibilityDiagramOriginal)}</text
      >
    </g>
  </svg>
</section>
