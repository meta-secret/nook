<script lang="ts">
  import { AppWindow, LockKeyholeOpen, Vault } from '@lucide/svelte'
  import { I18N_KEYS as K, type I18nKey } from '../../../../generated/i18n-keys'
  let { t }: { t: (key: I18nKey) => string } = $props()

  const workflows = [
    {
      title: K.CompatibilityDiagramMigration,
      context: K.CompatibilityDiagramNewFormat,
      steps: [
        { label: K.CompatibilityDiagramOlderData, icon: Vault },
        { label: K.CompatibilityDiagramMigrateCopy, icon: AppWindow },
        { label: K.CompatibilityDiagramUpgradedData, icon: Vault },
      ],
    },
    {
      title: K.CompatibilityDiagramMatching,
      context: K.CompatibilityDiagramWhenFailed,
      steps: [
        { label: K.CompatibilityDiagramOriginalData, icon: Vault },
        { label: K.CompatibilityDiagramSelectReader, icon: AppWindow },
        { label: K.CompatibilityDiagramOpenOriginal, icon: LockKeyholeOpen },
      ],
    },
  ]
</script>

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
            <span class="symbol"
              ><step.icon
                size={19}
                strokeWidth={1.5}
                aria-hidden="true"
              /></span
            >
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
    width: 26px;
    height: 26px;
    display: grid;
    place-items: center;
  }
  li:not(:last-child)::before {
    content: '';
    position: absolute;
    top: 13px;
    left: 32px;
    right: 0;
    height: 1px;
    background: var(--muted-foreground);
  }
  li:not(:last-child)::after {
    content: '';
    position: absolute;
    top: 11px;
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
    }
    .step-label {
      font-size: 0.875rem;
      line-height: 1.4;
    }
    li:not(:last-child)::before {
      top: calc(50% + 11px);
      bottom: -9px;
      left: 13px;
      width: 1px;
      height: auto;
    }
    li:not(:last-child)::after {
      display: none;
    }
  }
</style>
