<!-- The Rust checklist owns progress. Optional import and the extension
     preview never count as setup actions. -->
<script lang="ts">
  import { ArrowRight, Check, Download, Lock, X } from '@lucide/svelte'
  import {
    NookIdentityNextStep,
    NookIdentityProtectionTask,
    NookIdentityProtectionTaskState,
    type NookIdentityHealth,
    type NookIdentityProtectionStep,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ExtensionSetupPreview from './ExtensionSetupPreview.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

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
      class="grid size-8 flex-none place-items-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
      aria-label={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
      title={vault.t(I18N_KEYS.IdentityOverviewClosePanel)}
      data-testid="identity-protection-close"
      onclick={onClose}
    >
      <X class="size-4" aria-hidden="true" />
    </button>
  </header>

  <ol class="grid min-w-0 grid-cols-1">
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
            <h3 class="flex flex-wrap items-center gap-x-2 gap-y-1 text-[0.9375rem] font-semibold">
              {taskTitle(step)}
              {#if done}
                <span class="sr-only">{vault.t(I18N_KEYS.IdentityProtectionDone)}</span>
              {:else if extension}
                <span class="border border-border px-1.5 py-0.5 text-xs font-medium text-muted-foreground">
                  {vault.t(I18N_KEYS.IdentityProtectionRecommended)}
                </span>
              {/if}
            </h3>
            {#if !done || extension}
              <span class="text-[0.8125rem] text-pretty text-muted-foreground">
                {taskDetail(step)}
              </span>
            {/if}
          </div>
          {#if step.state === NookIdentityProtectionTaskState.Open}
            <Button
              type="button"
              size="sm"
              variant={lead ? 'default' : 'outline'}
              class="h-auto min-h-10 min-w-0 whitespace-normal wrap-anywhere {lead ? '' : 'border-muted-foreground'}"
              data-testid={lead ? 'identity-protection-action' : 'identity-protection-later-action'}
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
        {#if extension}
          <div class="sample-row">
            <ExtensionSetupPreview {vault} />
          </div>
        {/if}
      </li>
    {/each}
  </ol>
  {#if onImport}
    <div class="border-t border-border pt-3">
      <button
        type="button"
        class="flex min-h-11 w-full cursor-pointer items-center gap-3 text-left text-sm font-medium hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-50"
        data-testid="identity-protection-import"
        aria-expanded={importChooser?.expanded}
        aria-controls={importChooser?.id}
        disabled={busy}
        onclick={onImport}
      >
        <Download class="size-4 shrink-0" aria-hidden="true" />
        <span class="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
          {vault.t(I18N_KEYS.IdentityProtectionImportPasswords)}
          <span class="text-xs font-normal text-muted-foreground">{vault.t(I18N_KEYS.CommonOptional)}</span>
          {#if importVaultName}
            <span class="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground">
              <ArrowRight class="size-3 shrink-0" aria-hidden="true" />
              <bdi class="wrap-anywhere">{importVaultName}</bdi>
            </span>
          {/if}
        </span>
        <ArrowRight class="size-4 shrink-0" aria-hidden="true" />
      </button>
    </div>
  {/if}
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
  .step:not(:last-child) {
    padding-bottom: 1.25rem;
  }
  .step:not(:last-child)::before {
    content: '';
    position: absolute;
    top: 2.25rem;
    bottom: -0.25rem;
    left: 1rem;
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
  .sample-row {
    grid-column: 2;
  }
  @container (width < 33rem) {
    .step-body {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.5rem;
    }
    .sample-row {
      grid-column: 1 / -1;
    }
  }
</style>
