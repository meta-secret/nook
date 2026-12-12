<script lang="ts">
  import { Label } from '$lib/components/ui/label'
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
    <legend class="sr-only">{t(K.CompatibilityExampleLegend)}</legend>
    <div class="grid grid-cols-[0.85fr_1.15fr_1.1fr] border-b border-border">
      {#each examples as example (example.label)}
        <Label
          variant="plain"
          class="relative flex min-h-11 cursor-pointer items-center justify-center px-1 text-center text-sm leading-tight has-checked:font-semibold has-checked:shadow-[inset_0_-2px_currentColor] has-focus-visible:outline-2 has-focus-visible:outline-ring"
        >
          <input
            class="sr-only"
            type="radio"
            name={id}
            value={example}
            bind:group={selected}
          />
          {t(example.label)}
        </Label>
      {/each}
    </div>
  </fieldset>

  {#snippet safe()}
    <g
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
  {#snippet reader()}
    <g
      stroke="currentColor"
      fill="var(--card)"
      stroke-width="1.7"
      stroke-linejoin="round"
    >
      <rect x="-17" y="-14" width="34" height="25" rx="2" />
      <path d="M-5 12v3m10-3v3m-16 1h22M-4 4V-8l8 12V-8" fill="none" />
    </g>
  {/snippet}

  {#snippet node(
    label: string,
    position: string,
    isVault: boolean,
    copy = false,
  )}
    <div class="node {position}" data-testid={isVault ? 'example-vault' : 'example-reader'}>
      <svg viewBox="-22 -20 44 40" aria-hidden="true">
        {#if isVault}
          {#if copy}<g transform="translate(4 -4)">{@render safe()}</g>{/if}
          {@render safe()}
        {:else}
          {@render reader()}
        {/if}
      </svg>
      <span>{label}</span>
    </div>
  {/snippet}

  <div class="mt-3">
    <p aria-live="polite" class="text-sm text-muted-foreground">
      {t(selected.summary)}
    </p>
    <div
      class="scene"
      class:branched={selected !== examples[0]}
      role="img"
      aria-label={t(selected.summary)}
    >
      <svg
        class="routes"
        viewBox="0 0 300 100"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <g
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          {#if selected === examples[0]}
            <path d="M74 20H218m-6-5 6 5-6 5" />
          {:else if selected === examples[1]}
            <path d="M74 20h71q8 0 14 6l61 60" stroke-dasharray="3 4" />
            <path
              d="m217 83 8 8m0-8-8 8 M74 100h144m-6-5 6 5-6 5"
            />
          {:else}
            <path
              d="M74 20h144m-6-5 6 5-6 5 M92 20q8 0 8 8v66q0 6 6 6h15m58 0h39m-6-5 6 5-6 5"
            />
          {/if}
        </g>
      </svg>
      {#if selected === examples[0]}
        {@render node(t(K.CompatibilityExampleLatestReader), 'source', false)}
        <span class="read-label">{t(K.CompatibilityExampleReads)}</span>
        {@render node(t(K.CompatibilityExampleOriginal), 'direct', true)}
      {:else if selected === examples[1]}
        {@render node(t(K.CompatibilityExampleLatestReader), 'source muted', false)}
        {@render node(t(K.CompatibilityExampleMatching), 'source older', false)}
        <span class="read-label outcome">{t(K.CompatibilityExampleCannotRead)}</span>
        <span class="read-label outcome second">{t(K.CompatibilityExampleCanRead)}</span>
        {@render node(t(K.CompatibilityExampleOriginal), 'lower', true)}
      {:else}
        {@render node(t(K.CompatibilityExampleOriginal), 'source', true)}
        {@render node(t(K.CompatibilityExampleKept), 'upper', true)}
        {@render node('Nook', 'process', false)}
        {@render node(t(K.CompatibilityExampleCopy), 'lower', true, true)}
      {/if}
    </div>
  </div>
</section>

<style>
  .scene {
    position: relative;
    display: grid;
    grid-template-columns: 100%;
    margin: 0.25rem auto 0;
    max-width: 25rem;
  }
  .scene.branched {
    grid-template-rows: 5rem auto;
  }
  .routes {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 6.25rem;
    overflow: visible;
    pointer-events: none;
    color: var(--muted-foreground);
  }
  .node {
    position: relative;
    grid-column: 1;
    grid-row: 1;
    align-self: start;
    transform: translateX(-50%);
    width: 35%;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
    gap: 0.2rem;
    font-size: 0.875rem;
    font-weight: 500;
    line-height: 1.15;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .node svg {
    width: 2.75rem;
    height: 2.5rem;
  }
  .source {
    left: 17.5%;
  }
  .direct,
  .upper,
  .lower {
    left: 82.5%;
  }
  .upper span,
  .lower span,
  .direct span {
    width: 120%;
    justify-self: end;
  }
  .lower,
  .process {
    grid-row: 2;
  }
  .process {
    left: 50%;
    width: 25%;
  }
  .older, .read-label.second {
    grid-row: 2;
  }
  .older span {
    width: 120%;
    justify-self: start;
  }
  .read-label {
    position: relative;
    grid-column: 1;
    grid-row: 1;
    align-self: start;
    justify-self: center;
    top: 1.25rem;
    transform: translateY(-50%);
    padding-inline: 0.3rem;
    background: var(--card);
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .read-label.outcome {
    max-width: 41%;
    text-align: center;
    text-wrap: balance;
    line-height: 1.15;
  }
  .muted {
    color: var(--muted-foreground);
  }
</style>
