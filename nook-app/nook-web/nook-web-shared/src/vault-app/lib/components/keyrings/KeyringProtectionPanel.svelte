<!-- The keyring's setup journey: every checklist step in order, finished ones
     folded to one line, the current one leading with its action, the rest
     ahead on the rail, then what the finished journey unlocks. Optional
     import follows as one quiet row; it is not a step. -->
<script lang="ts">
  import { ArrowRight, Check, ChevronDown, ChevronRight, Download, Flag, Lock, X } from '@lucide/svelte'
  import {
    NookKeyringNextStep,
    NookKeyringProtectionTask,
    NookKeyringProtectionTaskState,
    type NookKeyringHealth,
    type NookKeyringProtectionStep,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import ExtensionCapabilitiesGuide from './ExtensionCapabilitiesGuide.svelte'
  import { JourneyPlace, offersBrowserExtension } from './protection-step'
  import { KeyringCardLabels } from './keyring-card-labels'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    health,
    keyringName,
    busy = false,
    onAction,
    onImport,
    importVaultName,
    importChooser,
    syncSummary = '',
    onClose,
  }: {
    vault: VaultState
    health: NookKeyringHealth
    keyringName: string
    busy?: boolean
    /** Take the step that finishes an open task. */
    onAction: (action: NookKeyringNextStep) => void
    onImport?: () => void
    importVaultName?: string
    importChooser?: { id: string; expanded: boolean }
    /** Where the keyring syncs, for example the cloud and its account. */
    syncSummary?: string
    onClose: () => void
  } = $props()

  const labels = $derived(new KeyringCardLabels(vault))

  const panelId = $props.id()
  const progress = $derived(health.progress)
  const journey = $derived.by(() => {
    const steps = health.checklist
    const current = steps.find(
      (step) => step.state === NookKeyringProtectionTaskState.Open,
    )
    return steps.map((step) => ({
      step,
      place:
        step.state === NookKeyringProtectionTaskState.Done
          ? JourneyPlace.Done
          : step === current
            ? JourneyPlace.Current
            : JourneyPlace.Ahead,
    }))
  })
  const finished = $derived(health.isComplete)
  const offersExtension = $derived(offersBrowserExtension(health))

  const progressText = $derived(labels.progress(health))

  /** The loss the keyring is open to now: the first protection not done.
   * The browser extension protects nothing, so it names no risk. */
  const risk = $derived.by(() => {
    const open = journey.find(({ place }) => place !== JourneyPlace.Done)
    if (!open) return ''
    switch (open.step.task) {
      case NookKeyringProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionRiskLocal)
      case NookKeyringProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionRiskOneDevice)
      case NookKeyringProtectionTask.BrowserExtension:
        return ''
    }
  })

  function taskId(step: NookKeyringProtectionStep): string {
    switch (step.task) {
      case NookKeyringProtectionTask.CopyOutsideBrowser:
        return 'copy'
      case NookKeyringProtectionTask.SecondDevice:
        return 'device'
      case NookKeyringProtectionTask.BrowserExtension:
        return 'extension'
    }
  }

  function taskState(step: NookKeyringProtectionStep): string {
    switch (step.state) {
      case NookKeyringProtectionTaskState.Done:
        return 'done'
      case NookKeyringProtectionTaskState.Open:
        return 'open'
      case NookKeyringProtectionTaskState.Blocked:
        return 'blocked'
    }
  }

  function taskTitle(step: NookKeyringProtectionStep): string {
    switch (step.task) {
      case NookKeyringProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionCopyTitle)
      case NookKeyringProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionDeviceTitle)
      case NookKeyringProtectionTask.BrowserExtension:
        return vault.t(I18N_KEYS.IdentityProtectionExtensionTitle)
    }
  }

  /** Why an unfinished step matters, or what it waits for. */
  function taskDetail(step: NookKeyringProtectionStep): string {
    if (step.state === NookKeyringProtectionTaskState.Blocked)
      return vault.t(I18N_KEYS.IdentityProtectionDeviceBlocked)
    switch (step.task) {
      case NookKeyringProtectionTask.CopyOutsideBrowser:
        return vault.t(I18N_KEYS.IdentityProtectionCopyWhy)
      case NookKeyringProtectionTask.SecondDevice:
        return vault.t(I18N_KEYS.IdentityProtectionDeviceWhy)
      case NookKeyringProtectionTask.BrowserExtension:
        return vault.t(
          step.action === NookKeyringNextStep.ConnectExtension
            ? I18N_KEYS.IdentityProtectionExtensionConnectWhy
            : I18N_KEYS.IdentityProtectionExtensionWhy,
        )
    }
  }

  /** What a finished step's one line names after its title. */
  function doneSummary(step: NookKeyringProtectionStep): string {
    switch (step.task) {
      case NookKeyringProtectionTask.CopyOutsideBrowser:
        return syncSummary
      case NookKeyringProtectionTask.SecondDevice:
        return ''
      case NookKeyringProtectionTask.BrowserExtension:
        return vault.t(I18N_KEYS.IdentityProtectionExtensionConnected)
    }
  }

  function actionLabel(action: NookKeyringNextStep): string {
    switch (action) {
      case NookKeyringNextStep.AddSyncProvider:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddSync)
      case NookKeyringNextStep.AddCloudProvider:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddCloud)
      case NookKeyringNextStep.AddDevice:
        return vault.t(I18N_KEYS.IdentityProtectionActionAddDevice)
      case NookKeyringNextStep.InstallExtension:
        return vault.t(I18N_KEYS.IdentityProtectionActionInstallExtension)
      case NookKeyringNextStep.ConnectExtension:
        return vault.t(I18N_KEYS.IdentityProtectionActionConnectExtension)
      case NookKeyringNextStep.Done:
        return vault.t(I18N_KEYS.IdentityProtectionDone)
    }
  }
</script>

{#snippet doneLine(step: NookKeyringProtectionStep)}
  {@const summary = doneSummary(step)}
  <span class="marker" aria-hidden="true"><Check class="size-3.5" /></span>
  <span class="done-copy">
    <span class="done-title">
      {taskTitle(step)} <span class="sr-only">{vault.t(I18N_KEYS.IdentityProtectionDone)}</span>
    </span>
    {#if summary}
      <span class="separator" aria-hidden="true">·</span>
      <span
        class="done-summary"
        {...step.task === NookKeyringProtectionTask.CopyOutsideBrowser
          ? { 'data-testid': 'keyring-protection-sync-summary' }
          : {}}>{summary}</span
      >
    {/if}
  </span>
{/snippet}

<div class="guide grid min-w-0 grid-cols-1 content-start gap-5" data-testid="keyring-protection">
  <header class="grid min-w-0 gap-3">
    <div class="flex items-start justify-between gap-3">
      <!-- The title names the outcome; the keyring's own name stays a quiet
           label below it so several keyrings can still be told apart. -->
      <div class="grid min-w-0 gap-0.5">
        <h2 class="wrap-anywhere text-lg font-semibold tracking-tight text-foreground">
          {vault.t(I18N_KEYS.IdentityProtectionPanelTitle)}
        </h2>
        <p
          class="wrap-anywhere text-xs text-muted-foreground"
          data-testid="keyring-protection-keyring"
        >
          <bdi>{keyringName}</bdi>
        </p>
      </div>
      <Button
        variant="plain"
        class="hide-guide"
        data-testid="keyring-protection-close"
        onclick={onClose}
      >
        {vault.t(I18N_KEYS.IdentityProtectionHideSetup)}
        <X class="size-4" aria-hidden="true" />
      </Button>
    </div>
    <div class="progress">
      <div
        class="rail"
        role="progressbar"
        aria-label={vault.t(I18N_KEYS.IdentityProtectionProgressLabel)}
        aria-valuemin={0}
        aria-valuemax={progress.total}
        aria-valuenow={progress.done}
        aria-valuetext={progressText}
        data-testid="keyring-protection-progress"
      >
        {#each journey as { step, place } (step.task)}
          <span class="segment" data-place={place}></span>
        {/each}
      </div>
      <span class="progress-count" aria-hidden="true">{progressText}</span>
    </div>
    {#if risk}
      <p
        class="max-w-[56ch] text-sm text-pretty text-muted-foreground"
        data-testid="keyring-protection-risk"
      >
        {risk}
      </p>
    {/if}
  </header>

  <ol class="journey">
    {#each journey as { step, place }, index (step.task)}
      <li
        class="step"
        data-testid="keyring-protection-step"
        data-task={taskId(step)}
        data-state={taskState(step)}
        data-place={place}
        {...place === JourneyPlace.Current ? { 'aria-current': 'step' } : {}}
      >
        {#if place === JourneyPlace.Done}
          {#if step.action !== NookKeyringNextStep.Done}
            <details class="done">
              <summary class="done-line">
                {@render doneLine(step)}
                <ChevronDown class="done-chevron size-3.5" aria-hidden="true" />
              </summary>
              <div class="done-extra">
                <Button
                  variant="plain"
                  class="quiet-link"
                  data-testid="keyring-protection-add-another"
                  disabled={busy}
                  onclick={() => onAction(step.action)}
                >
                  {vault.t(I18N_KEYS.IdentityProtectionActionAddAnotherSync)}
                </Button>
              </div>
            </details>
          {:else}
            <div class="done-line">{@render doneLine(step)}</div>
          {/if}
        {:else}
          <span class="marker" aria-hidden="true">
            {#if step.state === NookKeyringProtectionTaskState.Blocked}
              <Lock class="size-3.5" />
            {:else}
              {index + 1}
            {/if}
          </span>
          <div class="step-main">
            <div class="step-body">
              <div class="step-copy">
                <h3 class="step-title">{taskTitle(step)}</h3>
                <span class="detail" id={`${panelId}-${taskId(step)}`}>{taskDetail(step)}</span>
              </div>
              {#if place === JourneyPlace.Current}
                <Button
                  type="button"
                  size="sm"
                  class="h-auto min-h-10 min-w-0 whitespace-normal wrap-anywhere"
                  data-testid="keyring-protection-action"
                  disabled={busy}
                  onclick={() => onAction(step.action)}
                >
                  {actionLabel(step.action)}
                  <ArrowRight aria-hidden="true" />
                </Button>
              {:else if step.state === NookKeyringProtectionTaskState.Open}
                <!-- Doable now beside the current step: a smaller alternative. -->
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  class="h-auto min-h-8 min-w-0 px-2.5 text-[0.8125rem] whitespace-normal wrap-anywhere"
                  data-testid="keyring-protection-later-action"
                  aria-describedby={`${panelId}-${taskId(step)}`}
                  disabled={busy}
                  onclick={() => onAction(step.action)}
                >
                  {actionLabel(step.action)}
                </Button>
              {/if}
            </div>
            {#if place === JourneyPlace.Current && step.task === NookKeyringProtectionTask.BrowserExtension}
              <ExtensionCapabilitiesGuide {vault} />
            {/if}
          </div>
        {/if}
      </li>
    {/each}
    <li class="step finish" data-testid="keyring-protection-finish" data-reached={finished}>
      <span class="marker" aria-hidden="true"><Flag class="size-3.5" /></span>
      <div class="step-copy">
        <span class="step-title">{vault.t(I18N_KEYS.IdentityProtectionFinishTitle)}</span>
        <span class="detail">
          {vault.t(
            offersExtension
              ? I18N_KEYS.IdentityProtectionFinishDetailExtension
              : I18N_KEYS.IdentityProtectionFinishDetail,
          )}
        </span>
      </div>
    </li>
  </ol>

  {#if onImport}
    <div class="extra">
      <Button
        variant="plain"
        class="row-action"
        data-testid="keyring-protection-import"
        aria-label={vault.t(I18N_KEYS.IdentityProtectionImportPasswords)}
        aria-describedby={`${panelId}-import-note ${panelId}-import`}
        {...importChooser ? { 'aria-expanded': importChooser.expanded, 'aria-controls': importChooser.id } : {}}
        disabled={busy}
        onclick={onImport}
      >
        <span class="marker" aria-hidden="true"><Download class="size-3.5" /></span>
        <span class="step-copy">
          <span class="step-title">
            {vault.t(I18N_KEYS.IdentityProtectionImportPasswords)}
            <span class="note" id={`${panelId}-import-note`}>{vault.t(I18N_KEYS.CommonOptional)}</span>
          </span>
          <span id={`${panelId}-import`} class="detail">
            {#if importVaultName}
              {vault.t(I18N_KEYS.HelpVisualDestination)} · <bdi>{importVaultName}</bdi>
            {:else}
              {vault.t(I18N_KEYS.ReceiverChooseVault)}
            {/if}
          </span>
        </span>
        <ChevronRight class="row-chevron size-4 self-center" aria-hidden="true" />
      </Button>
    </div>
  {/if}
</div>

<style>
  .guide {
    container-type: inline-size;
  }
  /* Closing hides the guide; the keyring row reopens it. */
  .guide :global(.hide-guide) {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.25rem;
    padding-inline: 0.625rem 0.5rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    transition: color 120ms;
  }
  .guide :global(.hide-guide:hover) {
    color: var(--foreground);
  }
  .guide :global(.hide-guide:focus-visible),
  .guide :global(.quiet-link:focus-visible),
  .done-line:focus-visible,
  .guide :global(.row-action:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  /* The journey at a glance: one flat segment per step. */
  .progress {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .rail {
    display: flex;
    flex: 1;
    gap: 0.25rem;
    max-width: 18rem;
  }
  .segment {
    flex: 1;
    height: 0.25rem;
    background: var(--border);
  }
  .segment[data-place='done'] {
    background: var(--success);
  }
  /* The current step is one whole segment in a lighter tint: a half-filled
     segment read as two, so the rail no longer matched its count. */
  .segment[data-place='current'] {
    background: color-mix(in srgb, var(--primary) 45%, var(--border));
  }
  .progress-count {
    color: var(--muted-foreground);
    font: 500 0.75rem var(--font-mono);
    letter-spacing: 0.04em;
    white-space: nowrap;
  }
  .journey {
    display: grid;
    gap: 1rem;
  }
  /* Markers sit centred in one column so the rail runs straight through. */
  .step {
    --marker: 2rem;
    --marker-top: 0.25rem;
    position: relative;
    display: grid;
    grid-template-columns: 2.5rem minmax(0, 1fr);
    align-items: start;
    gap: 0.75rem;
  }
  .step[data-place='done'] {
    --marker: 1.5rem;
    --marker-top: 0;
    display: block;
  }
  .step[data-place='current'] {
    --marker: 2.5rem;
    --marker-top: 0;
  }
  .journey > .step:not(:last-child)::before {
    content: '';
    position: absolute;
    top: calc(var(--marker-top) + var(--marker) + 0.25rem);
    bottom: -0.75rem;
    left: 1.25rem;
    pointer-events: none;
    border-left: 1px dashed var(--border);
  }
  .journey > .step[data-place='done']::before {
    border-left-style: solid;
    border-color: color-mix(in srgb, var(--success) 60%, transparent);
  }
  .marker {
    display: grid;
    place-items: center;
    justify-self: center;
    width: var(--marker);
    height: var(--marker);
    margin-top: var(--marker-top);
    border: 1px solid var(--border);
    border-radius: 50%;
    color: var(--muted-foreground);
    font: 500 0.8125rem var(--font-mono);
  }
  .step[data-place='current'] .marker {
    background: var(--primary);
    color: var(--primary-foreground);
    border-color: var(--primary);
    box-shadow: 0 0 0 0.25rem color-mix(in srgb, var(--primary) 16%, transparent);
    font-size: 0.9375rem;
  }
  .step[data-place='done'] .marker,
  .finish[data-reached='true'] .marker {
    color: var(--success);
    border-color: currentColor;
  }
  /* A finished step folds to one line; its extras open beneath it. */
  .done-line {
    display: grid;
    grid-template-columns: 2.5rem minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    min-height: 1.5rem;
  }
  summary.done-line {
    cursor: pointer;
    list-style: none;
  }
  summary.done-line::-webkit-details-marker {
    display: none;
  }
  .done-copy {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 0.375rem;
    min-width: 0;
    font-size: 0.875rem;
    overflow-wrap: anywhere;
  }
  .done-title {
    font-weight: 600;
  }
  .separator,
  .done-summary {
    color: var(--muted-foreground);
  }
  .done-line :global(.done-chevron) {
    color: var(--muted-foreground);
    transition: rotate 120ms;
  }
  .done[open] :global(.done-chevron) {
    rotate: 180deg;
  }
  summary.done-line:hover :global(.done-chevron) {
    color: var(--foreground);
  }
  .done-extra {
    display: grid;
    padding: 0.25rem 0 0 3.25rem;
  }
  .guide :global(.quiet-link) {
    justify-self: start;
    min-height: 2rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .guide :global(.quiet-link:enabled:hover) {
    color: var(--foreground);
  }
  .guide :global(.quiet-link:disabled) {
    opacity: 0.5;
  }
  .step-main {
    display: grid;
    gap: 0.25rem;
    min-width: 0;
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
  .step-title {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    font-size: 0.9375rem;
    font-weight: 600;
  }
  .step[data-place='current'] .step-title {
    font-size: 1.0625rem;
  }
  /* Steps ahead and the finish wait quietly on the rail. */
  .step[data-place='ahead'] .step-title {
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .step[data-place='ahead'] .step-body {
    min-height: 2rem;
  }
  .detail {
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-wrap: pretty;
  }
  .finish[data-reached='false'] .step-title {
    color: var(--muted-foreground);
  }
  /* Optional import: one quiet row after the journey, not a step. */
  .extra {
    padding-top: 0.75rem;
    border-top: 1px solid var(--border);
  }
  .note {
    color: var(--muted-foreground);
    font-size: 0.75rem;
    font-weight: 500;
  }
  .note::first-letter {
    text-transform: uppercase;
  }
  .guide :global(.row-action) {
    --marker: 2rem;
    --marker-top: 0.25rem;
    display: grid;
    grid-template-columns: 2.5rem minmax(0, 1fr) auto;
    align-items: start;
    gap: 0.75rem;
    width: 100%;
    min-height: 3.25rem;
    padding-block: 0.25rem;
    padding-right: 0.5rem;
    text-align: start;
  }
  .guide :global(.row-action:enabled) {
    cursor: pointer;
  }
  .guide :global(.row-action:enabled:is(:hover, :focus-visible)) {
    background:
      radial-gradient(circle 1rem at calc(100% - 1rem) 50%, var(--accent), transparent),
      radial-gradient(ellipse 46% 50% at 46% center, var(--accent) 30%, transparent);
  }
  .guide :global(.row-action) :global(.row-chevron) {
    color: var(--muted-foreground);
  }
  .guide :global(.row-action:enabled:is(:hover, :focus-visible)) :global(.marker) {
    background: var(--accent);
  }
  .guide :global(.row-action:enabled:is(:hover, :focus-visible)) :global(.marker),
  .guide :global(.row-action:enabled:is(:hover, :focus-visible)) :global(.row-chevron) {
    color: var(--foreground);
    border-color: currentColor;
  }
  .guide :global(.row-action:disabled) {
    opacity: 0.5;
  }
  @container (width < 33rem) {
    .step-body {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.5rem;
    }
  }
</style>
