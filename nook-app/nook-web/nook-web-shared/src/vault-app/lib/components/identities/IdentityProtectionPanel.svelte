<!-- Optional import is part of setup but does not count toward protection progress. -->
<script lang="ts">
  import { ArrowRight, Check, ChevronRight, Download, Lock, X } from '@lucide/svelte'
  import {
    NookIdentityNextStep,
    NookIdentityProtectionTask,
    NookIdentityProtectionTaskState,
    type NookIdentityHealth,
    type NookIdentityProtectionStep,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

  type SecondaryTask = {
    readonly step: NookIdentityProtectionStep
    readonly number: number
  }

  let {
    vault,
    health,
    identityName,
    busy = false,
    onAction,
    onImport,
    importVaultName,
    importChooser,
    onClose,
  }: {
    vault: VaultState
    health: NookIdentityHealth
    identityName: string
    busy?: boolean
    /** Take the step that finishes an open task. */
    onAction: (action: NookIdentityNextStep) => void
    onImport?: () => void
    importVaultName?: string
    importChooser?: { id: string; expanded: boolean }
    onClose: () => void
  } = $props()

  const panelId = $props.id()
  const steps = $derived(health.checklist)

  /** The step the journey is at: the first one that can be done now, or -1
   * when none can. */
  const leadIndex = $derived(
    steps.findIndex(
      (step) => step.state === NookIdentityProtectionTaskState.Open,
    ),
  )

  const title = $derived.by(() => {
    const titleRequest: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.IdentityProtectionPanelTitle,
      replacements: { identity: identityName },
    }
    return vault.t(titleRequest)
  })

  /** The loss the identity is open to now: the first protection not done.
   * The browser extension protects nothing, so it names no risk. */
  const risk = $derived.by(() => {
    const open = steps.find(
      (step) => step.state !== NookIdentityProtectionTaskState.Done,
    )
    if (!open) return ''
    switch (open.task) {
      case NookIdentityProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionRiskLocal)
      case NookIdentityProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionRiskOneDevice)
      case NookIdentityProtectionTask.BrowserExtension:
        return ''
    }
  })

  function taskId(step: NookIdentityProtectionStep): string {
    switch (step.task) {
      case NookIdentityProtectionTask.CopyOutsideBrowser:
        return 'copy'
      case NookIdentityProtectionTask.SecondDevice:
        return 'device'
      case NookIdentityProtectionTask.BrowserExtension:
        return 'extension'
    }
  }

  function taskTitle(step: NookIdentityProtectionStep): string {
    switch (step.task) {
      case NookIdentityProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionCopyTitle)
      case NookIdentityProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionDeviceTitle)
      case NookIdentityProtectionTask.BrowserExtension:
        return vault.t(I18N_KEYS.IdentityProtectionExtensionTitle)
    }
  }

  function taskDetail(step: NookIdentityProtectionStep): string {
    if (step.state === NookIdentityProtectionTaskState.Blocked)
      return vault.t(I18N_KEYS.IdentityProtectionDeviceBlocked)
    switch (step.task) {
      case NookIdentityProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionCopyWhy)
      case NookIdentityProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionDeviceWhy)
      case NookIdentityProtectionTask.BrowserExtension:
        if (step.state === NookIdentityProtectionTaskState.Done)
          return vault.t(I18N_KEYS.IdentityProtectionExtensionConnected)
        return vault.t(
          step.action === NookIdentityNextStep.ConnectExtension
            ? I18N_KEYS.IdentityProtectionExtensionConnectWhy
            : I18N_KEYS.IdentityProtectionExtensionWhy,
        )
    }
  }

  function actionLabel(action: NookIdentityNextStep): string {
    switch (action) {
      case NookIdentityNextStep.AddSyncProvider:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddSync)
      case NookIdentityNextStep.AddCloudProvider:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddCloud)
      case NookIdentityNextStep.AddDevice:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddDevice)
      case NookIdentityNextStep.InstallExtension:
        return vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension)
      case NookIdentityNextStep.ConnectExtension:
        return vault.t(I18N_KEYS.IdentityProtectionActionConnectExtension)
      case NookIdentityNextStep.Done:
        return vault.t(I18N_KEYS.IdentityProtectionDone)
    }
  }
</script>

<div class="guide grid min-w-0 grid-cols-1 content-start gap-4" data-testid="identity-protection">
  <header class="flex items-start justify-between gap-3">
    <div class="grid min-w-0 gap-1.5">
      <h2 class="wrap-anywhere text-lg font-semibold tracking-tight text-foreground">
        {title}
      </h2>
      {#if risk}
        <p
          class="max-w-[56ch] text-sm text-pretty text-muted-foreground"
          data-testid="identity-protection-risk"
        >
          {risk}
        </p>
      {/if}
    </div>
    <button
      type="button"
      class="nk-icon-btn flex-none"
      aria-label={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
      title={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
      data-testid="identity-protection-close"
      onclick={onClose}
    >
      <X class="size-4" aria-hidden="true" />
    </button>
  </header>

  {#snippet secondaryRow(task?: SecondaryTask)}
    {@const step = task?.step}
    {@const description = `${panelId}-${step ? taskId(step) : 'import'}`}
    {@const showNote = !step || step.task === NookIdentityProtectionTask.BrowserExtension}
    {@const label = step ? actionLabel(step.action) : vault.t(I18N_KEYS.IdentityProtectionImportPasswords)}
    <button
      type="button"
      class="row-action"
      data-testid={step ? 'identity-protection-later-action' : 'identity-protection-import'}
      aria-label={step ? `${taskTitle(step)} — ${label}` : label}
      aria-describedby={showNote ? `${description}-note ${description}` : description}
      {...!step && importChooser
        ? { 'aria-expanded': importChooser.expanded, 'aria-controls': importChooser.id }
        : {}}
      disabled={busy}
      onclick={step ? () => onAction(step.action) : onImport}
    >
      <span class="marker" aria-hidden="true">
        {#if task}
          {task.number}
        {:else}
          <Download class="size-3.5" />
        {/if}
      </span>
      <span class="step-copy">
        <span class="step-title">
          {step ? taskTitle(step) : label}
          {#if showNote}
            <span class="note" id={`${description}-note`}>
              {vault.t(step ? I18N_KEYS.IdentityProtectionRecommended : I18N_KEYS.CommonOptional)}
            </span>
          {/if}
        </span>
        <span id={description} class="detail">
          {#if step}
            {taskDetail(step)}
          {:else if importVaultName}
            {vault.t(I18N_KEYS.HelpVisualDestination)} · <bdi>{importVaultName}</bdi>
          {:else}
            {vault.t(I18N_KEYS.ReceiverChooseVault)}
          {/if}
        </span>
      </span>
      <ChevronRight class="row-chevron size-4 self-center" aria-hidden="true" />
    </button>
  {/snippet}

  <ol class="grid min-w-0 grid-cols-1 gap-5">
    {#each steps as step, index (step.task)}
      {@const done = step.state === NookIdentityProtectionTaskState.Done}
      {@const blocked = step.state === NookIdentityProtectionTaskState.Blocked}
      {@const lead = index === leadIndex}
      {@const extension = step.task === NookIdentityProtectionTask.BrowserExtension}
      <li
        class="step"
        data-testid="identity-protection-step"
        data-task={taskId(step)}
        data-state={done ? 'done' : blocked ? 'blocked' : 'open'}
        {...lead ? { 'aria-current': 'step' } : {}}
      >
        {#if !lead && step.state === NookIdentityProtectionTaskState.Open}
          {@const row: SecondaryTask = { step, number: index + 1 }}
          {@render secondaryRow(row)}
        {:else}
          <span class="marker" aria-hidden="true">
            {#if done}
              <Check class="size-4" />
            {:else if blocked}
              <Lock class="size-3.5" />
            {:else}
              {index + 1}
            {/if}
          </span>
          <div class="step-body">
            <div class="step-copy">
              <h3 class="step-title">
                {taskTitle(step)}
                {#if done}
                  <span class="sr-only">{vault.t(I18N_KEYS.IdentityProtectionDone)}</span>
                {:else if extension}
                  <span class="note">{vault.t(I18N_KEYS.IdentityProtectionRecommended)}</span>
                {/if}
              </h3>
              {#if !done || extension}
                <span class="detail">{taskDetail(step)}</span>
              {/if}
            </div>
            {#if lead}
              <Button
                type="button"
                size="sm"
                class="h-auto min-h-10 min-w-0 whitespace-normal wrap-anywhere"
                data-testid="identity-protection-action"
                disabled={busy}
                onclick={() => onAction(step.action)}
              >
                {actionLabel(step.action)}
                <ArrowRight aria-hidden="true" />
              </Button>
            {:else if done && step.action !== NookIdentityNextStep.Done}
              <Button
                type="button"
                size="sm"
                variant="link"
                class="h-auto min-h-9 min-w-0 justify-self-start px-0 whitespace-normal wrap-anywhere text-muted-foreground underline"
                data-testid="identity-protection-add-another"
                disabled={busy}
                onclick={() => onAction(step.action)}
              >
                {vault.t(I18N_KEYS.IdentityProtectionActionAddAnotherSync)}
              </Button>
            {/if}
          </div>
        {/if}
      </li>
    {/each}
    {#if onImport}
      <li class="step">
        {@render secondaryRow()}
      </li>
    {/if}
  </ol>
</div>

<style>
  .guide {
    container-type: inline-size;
  }
  .step {
    position: relative;
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr);
    align-items: start;
    gap: 0.75rem;
  }
  .row-action {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) auto;
    align-items: start;
    gap: 0.75rem;
    /* Extend the hit area into the gap without moving the step markers. */
    min-height: 3.75rem;
    margin-block: -0.5rem;
    padding-block: 0.5rem;
    padding-right: 0.5rem;
    text-align: start;
  }
  .row-action:enabled {
    cursor: pointer;
  }
  .row-action:enabled:is(:hover, :focus-visible) {
    background:
      radial-gradient(circle 1rem at calc(100% - 1rem) 50%, var(--accent), transparent),
      radial-gradient(ellipse 46% 50% at 46% center, var(--accent) 30%, transparent);
  }
  .row-action:enabled:is(:hover, :focus-visible) .marker {
    background: var(--accent);
  }
  .row-action .marker,
  .row-action :global(.row-chevron) {
    color: var(--muted-foreground);
  }
  .row-action:enabled:is(:hover, :focus-visible) .marker,
  .row-action:enabled:is(:hover, :focus-visible) :global(.row-chevron) {
    color: var(--foreground);
    border-color: currentColor;
  }
  .row-action:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .row-action:disabled {
    opacity: 0.5;
  }
  .step-title {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .note {
    color: var(--muted-foreground);
    font-size: 0.75rem;
    font-weight: 500;
  }
  .note::first-letter {
    text-transform: uppercase;
  }
  .detail {
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-wrap: pretty;
  }
  .step:not(:last-child)::before {
    content: '';
    position: absolute;
    top: 2.25rem;
    bottom: -1.5rem;
    left: 1rem;
    pointer-events: none;
    border-left: 1px dashed var(--border);
  }
  .step[data-state='done']::before {
    border-left-style: solid;
    border-color: var(--muted-foreground);
  }
  .marker {
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    margin-top: 0.25rem;
    border: 1px solid var(--border);
    border-radius: 50%;
    font: 500 0.8125rem var(--font-mono);
  }
  .step[aria-current] .marker {
    background: var(--primary);
    color: var(--primary-foreground);
    border-color: var(--primary);
  }
  .step[data-state='done'] .marker {
    color: var(--success);
    border-color: currentColor;
  }
  .step[data-state='blocked'] {
    color: var(--muted-foreground);
  }
  .step-body {
    display: grid;
    align-items: center;
    min-height: 2.5rem;
    grid-template-columns: minmax(0, 1fr) fit-content(47%);
    gap: 0.75rem;
  }
  .step-copy {
    display: grid;
    gap: 0.125rem;
    overflow-wrap: anywhere;
  }
  @container (width < 33rem) {
    .step-body {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.5rem;
    }
  }
</style>
