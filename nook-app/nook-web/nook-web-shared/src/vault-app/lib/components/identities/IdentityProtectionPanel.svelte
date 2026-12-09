<!-- Optional import is part of setup but does not count toward protection progress. -->
<script lang="ts">
  import { ArrowRight, Check, ChevronRight, Download, Lock, Puzzle, X } from '@lucide/svelte'
  import {
    NookIdentityNextStep,
    NookIdentityProtectionTask,
    NookIdentityProtectionTaskState,
    type NookIdentityHealth,
    type NookIdentityProtectionStep,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import ExtensionCapabilitiesGuide from './ExtensionCapabilitiesGuide.svelte'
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
    syncSummary = '',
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
    /** Where the keyring syncs, for example the cloud and its account. */
    syncSummary?: string
    onClose: () => void
  } = $props()

  const panelId = $props.id()
  /** The extension's sign-in, told inline: no diagram inside a side panel. */
  const storyMoments = [
    I18N_KEYS.IdentityProtectionExtensionVisitSite,
    I18N_KEYS.IdentityProtectionExtensionChooseSignIn,
    I18N_KEYS.IdentityProtectionExtensionSignedIn,
  ]
  const steps = $derived(health.checklist.filter(
    (step) => step.task !== NookIdentityProtectionTask.BrowserExtension,
  ))
  const extension = $derived(health.checklist.find(
    (step) => step.task === NookIdentityProtectionTask.BrowserExtension,
  ))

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
      class="hide-guide"
      data-testid="identity-protection-close"
      onclick={onClose}
    >
      {vault.t(I18N_KEYS.IdentityProtectionHideSetup)}
      <X class="size-4" aria-hidden="true" />
    </button>
  </header>

  <ol class="grid min-w-0 grid-cols-1 gap-5">
    {#each steps as step, index (step.task)}
      {@const done = step.state === NookIdentityProtectionTaskState.Done}
      {@const blocked = step.state === NookIdentityProtectionTaskState.Blocked}
      {@const lead = index === leadIndex}
      {@const summary =
        done && step.task === NookIdentityProtectionTask.CopyOutsideBrowser
          ? syncSummary
          : ''}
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
            <h3 class="step-title">
              {taskTitle(step)}
              {#if done}
                <span class="sr-only">{vault.t(I18N_KEYS.IdentityProtectionDone)}</span>
              {/if}
            </h3>
            {#if !done}
              <span class="detail">{taskDetail(step)}</span>
            {:else if summary}
              <span class="detail" data-testid="identity-protection-sync-summary"
                >{summary}</span
              >
            {/if}
            {#if done && step.action !== NookIdentityNextStep.Done}
              <button
                type="button"
                class="quiet-link"
                data-testid="identity-protection-add-another"
                disabled={busy}
                onclick={() => onAction(step.action)}
              >
                {vault.t(I18N_KEYS.IdentityProtectionActionAddAnotherSync)}
              </button>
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
          {/if}
        </div>
      </li>
    {/each}
  </ol>

  {#if extension || onImport}
    <section class="anytime" aria-labelledby={`${panelId}-anytime`}>
      <div>
        <h3 class="text-sm font-semibold" id={`${panelId}-anytime`}>
          {vault.t(I18N_KEYS.IdentityProtectionAnytimeTitle)}
        </h3>
        {#if extension && extension.state !== NookIdentityProtectionTaskState.Done && onImport}
          <p class="detail">{vault.t(I18N_KEYS.IdentityProtectionAnytimeDetail)}</p>
        {/if}
      </div>
      <ul class="extras">
        {#if extension}
          {@const extensionAction = extension.action}
          {@const done = extension.state === NookIdentityProtectionTaskState.Done}
          <li class="step extra" data-testid="identity-protection-step" data-task="extension" data-state={done ? 'done' : 'open'}>
            <span class="marker" aria-hidden="true">
              {#if done}<Check class="size-4" />{:else}<Puzzle class="size-3.5" />{/if}
            </span>
            <div class="step-body">
              <div class="step-copy">
                <span class="step-title">
                  {taskTitle(extension)}
                  {#if !done}<span class="tag">{vault.t(I18N_KEYS.IdentityProtectionRecommended)}</span>{/if}
                </span>
                <span class="detail" id={`${panelId}-extension`}>{taskDetail(extension)}</span>
                {#if !done && extensionAction === NookIdentityNextStep.InstallExtension}
                  <ol class="story" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionWhy)}>
                    {#each storyMoments as moment, index (moment)}
                      <li>{#if index}<ArrowRight class="size-3 shrink-0" aria-hidden="true" />{/if}{vault.t(moment)}</li>
                    {/each}
                  </ol>
                {/if}
              </div>
              {#if !done}
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  class="h-auto min-h-9 min-w-0 whitespace-normal wrap-anywhere"
                  data-testid="identity-protection-later-action"
                  aria-describedby={`${panelId}-extension`}
                  disabled={busy}
                  onclick={() => onAction(extensionAction)}
                >
                  {actionLabel(extension.action)}
                </Button>
              {/if}
            </div>
          </li>
          {#if !done}
            <li class="extra-guide"><ExtensionCapabilitiesGuide {vault} /></li>
          {/if}
        {/if}
        {#if onImport}
          <li class="step extra">
            <button
              type="button"
              class="row-action"
              data-testid="identity-protection-import"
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
            </button>
          </li>
        {/if}
      </ul>
    </section>
  {/if}
</div>

<style>
  .guide {
    container-type: inline-size;
  }
  /* Closing hides the guide; the keyring row reopens it. */
  .hide-guide {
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
  .hide-guide:hover {
    color: var(--foreground);
  }
  .hide-guide:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .quiet-link {
    justify-self: start;
    min-height: 2rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .quiet-link:enabled:hover {
    color: var(--foreground);
  }
  .quiet-link:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .quiet-link:disabled {
    opacity: 0.5;
  }
  /* Optional extras: one flat list of rows, no card inside the panel. */
  .anytime {
    display: grid;
    gap: 0.75rem;
    padding-top: 1rem;
    border-top: 1px solid var(--border);
  }
  .extras {
    display: grid;
  }
  .extras > li {
    padding-block: 0.75rem;
  }
  .extras > li:first-child {
    padding-top: 0.25rem;
  }
  .extras > li + li:not(.extra-guide) {
    border-top: 1px solid var(--border);
  }
  .extras > .extra-guide {
    padding-block: 0;
  }
  /* The guide's icon sits in the marker column, its title on the text edge. */
  .extra-guide :global(summary) {
    padding-inline-start: 0.5rem;
    gap: 1.25rem;
  }
  .tag {
    color: var(--success);
    font: 500 0.625rem/1.4 var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .story {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.5rem;
    margin-top: 0.25rem;
    color: var(--muted-foreground);
    font-size: 0.75rem;
  }
  .story li {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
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
  ol > .step:not(:last-child)::before {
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
