<script lang="ts">
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'

  let { t }: { t: (key: I18nKey) => string } = $props()
  const examples = [
    {
      label: K.CompatibilityExampleLatest,
      summary: K.CompatibilityExampleDirectSummary,
    },
    {
      label: K.CompatibilityExampleReader,
      summary: K.CompatibilityExampleReaderSummary,
    },
    {
      label: K.CompatibilityExampleUpgrade,
      summary: K.CompatibilityExampleUpgradeSummary,
    },
  ] as const
  let selected = $state.raw<(typeof examples)[number]>(examples[0])
  const id = $props.id()
</script>

<section
  aria-labelledby="compatibility-heading"
  class="mb-5 border border-border bg-card px-4 py-3"
>
  <h2 id="compatibility-heading" class="text-base font-semibold">
    {t(K.CompatibilityTitle)}
  </h2>
  <fieldset class="mt-3">
    <legend class="mb-1 text-xs text-muted-foreground"
      >{t(K.CompatibilityExampleLegend)}</legend
    >
    <div class="grid grid-cols-3 divide-x divide-border border border-border">
      {#each examples as example (example.label)}
        <label
          class="relative flex min-h-11 cursor-pointer items-center justify-center px-1 text-center text-xs leading-tight has-checked:bg-secondary has-checked:font-semibold has-checked:shadow-[inset_0_-2px_currentColor] has-focus-visible:outline-2 has-focus-visible:outline-ring"
        >
          <input
            class="sr-only"
            type="radio"
            name={id}
            value={example}
            bind:group={selected}
          />
          {t(example.label)}
        </label>
      {/each}
    </div>
  </fieldset>

  {#snippet safe(x: number, y: number)}
    <g
      transform={'translate(' + x + ' ' + y + ')'}
      stroke="currentColor"
      stroke-width="1.7"
      fill="var(--card)"
      stroke-linejoin="round"
    >
      <rect x="-17" y="-14" width="34" height="28" rx="3" />
      <rect x="-13" y="-10" width="26" height="20" rx="1" />
      <circle r="5" fill="var(--secondary)" />
      <path d="M0 -5v3m4 4-3-1m-5 1 3-1m-14-8v3m0 7v3" />
    </g>
  {/snippet}
  {#snippet reader(x: number, y: number)}
    <g
      transform={'translate(' + x + ' ' + y + ')'}
      stroke="currentColor"
      fill="var(--card)"
      stroke-width="1.7"
      stroke-linejoin="round"
    >
      <rect x="-17" y="-14" width="34" height="25" rx="2" />
      <path d="M-5 12v3m10-3v3m-16 1h22M-4 4V-8l8 12V-8" fill="none" />
    </g>
  {/snippet}

  <svg
    role="img"
    aria-label={t(selected.summary)}
    viewBox="0 0 284 126"
    class="mx-auto mt-3 block w-full max-w-96"
  >
    <g
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
      class="text-muted-foreground"
    >
      {#if selected === examples[0]}
        <path d="M66 56h132m-6-5 6 5-6 5" />
      {:else if selected === examples[1]}
        <path d="M66 59h43q7 0 7-7V34q0-6 6-6h66" stroke-dasharray="3 4" />
        <path
          d="m190 24 8 8m0-8-8 8 M66 59h43q7 0 7 7v18q0 6 6 6h76m-6-5 6 5-6 5"
        />
      {:else}
        <path
          d="M66 59h24q8 0 8-8V36q0-6 7-6h93m-6-5 6 5-6 5 M90 59q8 0 8 8v16q0 6 7 6h14m38 0h41m-6-5 6 5-6 5"
        />
      {/if}
    </g>
    {@render safe(46, 57)}
    <g text-anchor="middle" font-size="12" fill="currentColor">
      <text x="46" y="86">{t(K.CompatibilityExampleOriginal)}</text>
      {#if selected === examples[0]}
        {@render reader(229, 55)}
        <text x="229" y="86">{t(K.CompatibilityExampleLatestReader)}</text>
      {:else if selected === examples[1]}
        <g class="text-muted-foreground">
          {@render reader(229, 24)}
          <text x="229" y="53" fill="currentColor"
            >{t(K.CompatibilityExampleLatestReader)}</text
          >
        </g>
        {@render reader(229, 86)}
        <text x="219" y="117">{t(K.CompatibilityExampleMatching)}</text>
      {:else}
        {@render safe(229, 26)}
        <text x="218" y="55">{t(K.CompatibilityExampleKept)}</text>
        {@render reader(138, 87)}
        <text x="138" y="117">Nook</text>
        <g transform="translate(4 -4)">{@render safe(229, 87)}</g>
        {@render safe(229, 87)}
        <text x="221" y="117">{t(K.CompatibilityExampleCopy)}</text>
      {/if}
    </g>
  </svg>
  <div aria-live="polite" class="mt-1 grid text-sm text-muted-foreground">
    {#each examples as example (example.label)}
      <p class="col-start-1 row-start-1" class:invisible={example !== selected}>
        {t(example.summary)}
      </p>
    {/each}
  </div>
</section>
