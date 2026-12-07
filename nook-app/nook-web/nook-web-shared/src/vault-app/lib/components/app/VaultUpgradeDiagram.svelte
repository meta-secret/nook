<script lang="ts">
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  let { t }: { t: (key: I18nKey) => string } = $props()

  const workflows = [
    {
      title: K.CompatibilityDiagramMigration,
      context: K.CompatibilityDiagramNewFormat,
      steps: [
        { label: K.CompatibilityDiagramOlderData, art: original },
        { label: K.CompatibilityDiagramMigrateCopy, art: migrationApp },
        { label: K.CompatibilityDiagramUpgradedData, art: upgraded },
      ],
    },
    {
      title: K.CompatibilityDiagramMatching,
      context: K.CompatibilityDiagramWhenFailed,
      steps: [
        { label: K.CompatibilityDiagramOriginalData, art: original },
        { label: K.CompatibilityDiagramSelectReader, art: matchingApp },
        { label: K.CompatibilityDiagramOpenOriginal, art: openVault },
      ],
    },
  ]
</script>

{#snippet casing()}
  <path class="metal" d="M9 13 17 7h34l8 6v36l-7 6H12l-3-3Z" />
  <path class="face" d="M9 13h39l4 4v38H12l-3-3Z" />
  <path class="detail" d="m49 13 7-3m-4 8 7-5M14 55v3h6v-3m23 0v3h6v-3" />
{/snippet}

{#snippet door()}
  <rect class="metal" x="14" y="18" width="32" height="30" rx="3" />
  <path class="detail" d="M15 23h3v5h-3m0 10h3v5h-3" />
  <circle class="face" cx="30" cy="33" r="8" />
  <path d="M30 33v-6m0 6 5 3m-5-3-5 3" />
  <circle cx="30" cy="33" r="1.3" fill="currentColor" stroke="none" />
  <path class="detail" d="M42 29v8" />
{/snippet}

{#snippet keys()}
  <g stroke-width="1.8">
    <path class="metal" d="m71 34 3 2 8 14-3 2-2-3-2 .5-.7-2.4 1.5-1-5-8Z" />
    <path
      class="face"
      d="M63 35a5 5 0 1 1 6.5 4.1l-3.2 15.5-5 .8-.4-3 2-1.1-.4-2.5 1.8-1 .9-8.4A5 5 0 0 1 63 35Z"
    />
    <circle cx="67.8" cy="34.3" r="1.4" />
    <path
      class="accent-line"
      d="M66.5 34.3c-4.7-2.2-4.6-8.8.4-11.1 6.6-3.1 12.8 2.6 10.1 8.3-.9 2-2.5 3.5-4.4 4.1"
    />
  </g>
{/snippet}

{#snippet original()}
  {@render casing()}{@render door()}{@render keys()}
{/snippet}

{#snippet upgraded()}
  <path class="metal" d="m22 8 7-5h31l7 6v34l-6 5h-6V15l-5-4H22Z" />
  {@render casing()}{@render door()}{@render keys()}
  <path class="seal" d="m42 44 5-2 5 2 2 5-2 5-5 2-5-2-2-5Z" />
  <path class="accent-line" d="m43.5 49 2.4 2.4 4.7-5" />
{/snippet}

{#snippet windowFrame()}
  <path class="metal" d="M6 9h56l4 4v35l-3 3H7l-3-3V12Z" />
  <path class="face" d="M5 18h60v29l-3 3H8l-3-3Z" />
  <path class="detail" d="M10 13h2m4 0h2m4 0h2" />
  <path class="metal" d="m11 25 8-3 8 3v7c0 5-3 9-8 12-5-3-8-7-8-12Z" />
  <path d="M16 35v-7l6 8v-8" />
{/snippet}

{#snippet migrationApp()}
  {@render windowFrame()}
  <path class="metal" d="M33 22h14l4 4v15H33Z" />
  <path class="face" d="M38 26h13l5 5v14H38Z" />
  <path class="detail" d="M50 27v5h5m-13 4h8m-8 4h5" />
  <path class="seal" d="m55 36 9-4 9 4v7c0 6-4 11-9 14-6-3-9-8-9-14Z" />
  <path class="accent-line" d="m59 44 3.5 3.5 6-7" />
{/snippet}

{#snippet matchingApp()}
  {@render windowFrame()}
  <path class="detail" d="M33 25h21m-21 4h12M33 43h11" />
  <rect class="seal" x="31" y="32" width="29" height="7" rx="1" />
  <path class="accent-line" d="m34 35 1.8 1.8 2.8-3M42 35.5h13" />
  <path class="face" d="m54 38 14 8-6 1 3 7-4 1-3-7-4 4Z" />
{/snippet}

{#snippet openVault()}
  {@render casing()}
  <rect
    x="14"
    y="18"
    width="32"
    height="30"
    rx="2"
    fill="var(--muted-foreground)"
  />
  <path class="face" d="M19 31h9l3 3h10v8H19Z" />
  <path class="detail" d="M16 44h28" />
  <path class="metal" d="m14 18-11 5v29l11-4Z" />
  <path class="face" d="m4 24 7-3v24l-7 3Z" />
  <path d="M7 30v9" />
  {@render keys()}
{/snippet}

<div class="workflows">
  {#each workflows as workflow (workflow.title)}
    <figure aria-label={t(workflow.title)}>
      <figcaption>
        <h3 class="text-sm font-semibold">{t(workflow.title)}</h3>
        <p class="mt-0.5 text-xs leading-normal text-muted-foreground">
          {t(workflow.context)}
        </p>
      </figcaption>
      <ol class="steps" role="list">
        {#each workflow.steps as step (step.label)}
          <li>
            <svg
              class="symbol"
              viewBox="0 0 86 62"
              fill="none"
              stroke="currentColor"
              stroke-width="1.65"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
              focusable="false"
            >
              {@render step.art()}
            </svg>
            <span class="step-label">{t(step.label)}</span>
          </li>
        {/each}
      </ol>
    </figure>
  {/each}
</div>

<style>
  .workflows {
    display: grid;
    gap: 12px;
    padding: 0 0 14px;
  }
  figure {
    margin: 0;
    border: 1px solid var(--border);
    background: var(--background);
    padding: 12px;
  }
  .steps {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 12px 0 0;
    padding: 0;
    list-style: none;
    gap: 12px;
  }
  li {
    position: relative;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  .symbol {
    width: 86px;
    height: 62px;
    display: block;
    overflow: visible;
  }
  .symbol :global(.metal) {
    fill: var(--secondary);
  }
  .symbol :global(.face),
  .symbol :global(.seal) {
    fill: var(--card);
  }
  .symbol :global(.detail) {
    stroke-width: 1.2;
  }
  .symbol :global(.accent-line) {
    stroke: var(--ring);
    stroke-width: 2.2;
  }
  li:not(:last-child)::before {
    content: '';
    position: absolute;
    top: 31px;
    left: 87px;
    right: 0;
    height: 1px;
    background: var(--muted-foreground);
  }
  li:not(:last-child)::after {
    content: '';
    position: absolute;
    top: 29px;
    right: 0;
    width: 5px;
    height: 5px;
    border-right: 1px solid var(--muted-foreground);
    border-top: 1px solid var(--muted-foreground);
    transform: rotate(45deg);
  }
  .step-label {
    font-size: 0.8125rem;
    line-height: 1.35;
  }
  @media (max-width: 560px) {
    .steps {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }
    li {
      flex-direction: row;
      align-items: center;
      gap: 8px;
      min-height: 26px;
    }
    .symbol {
      flex: none;
      width: 70px;
      height: 51px;
    }
    .step-label {
      font-size: 0.875rem;
      line-height: 1.4;
    }
    li:not(:last-child)::before {
      top: calc(50% + 23px);
      bottom: -9px;
      left: 35px;
      width: 1px;
      height: auto;
    }
    li:not(:last-child)::after {
      display: none;
    }
  }
</style>
