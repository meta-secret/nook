<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { Eye, LoaderCircle } from '@lucide/svelte'
  import { focusAfterRender } from './login/focus-after-render'
  import SetupDockBack from './login/SetupDockBack.svelte'
  import SetupShell from './login/SetupShell.svelte'
  import { SetupDiagramTarget } from './login/setup-detail'
  import { setupMeter, type SetupMeterPosition } from './login/setup-shell'
  import { NookWordPinEntry, type NookWordPinSetup } from '$app-wasm'
  import {
    WordPinCheck,
    WordPinStage,
    WordPinFieldKind,
    type WordPinField,
    type WordPinFormState,
  } from './word-pin-state'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { InputOwnership } from '$lib/components/ui/input/input-ownership'
  import { Label } from '$lib/components/ui/label'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    DeviceProtectionActions,
    WordPinOperation,
    type WordPinRequest,
  } from '$lib/vault/device-protection.svelte'

  let { vault, operation, initializeSession, onSubmit, onCancel, welcome = false }: {
    welcome?: boolean
    vault: VaultState
    operation: WordPinOperation
    initializeSession: boolean
    onSubmit: (request: WordPinRequest) => Promise<void>
    onCancel: () => void
  } = $props()

  const field = $props.id()
  const formId = field + '-form'
  const mismatchId = field + '-mismatch'
  let input: WordPinField = { kind: WordPinFieldKind.Detached }
  const enrolling = $derived(operation === WordPinOperation.Enroll)
  const shell = $derived(welcome && enrolling)
  let stage = $state.raw<WordPinFormState>({ kind: WordPinStage.Generating })
  let missing = $state(false)
  const mismatch = $derived(
    stage.kind === WordPinStage.Confirming && stage.check === WordPinCheck.Differs,
  )
  const saving = $derived(stage.kind === WordPinStage.Submitting || vault.isVerifying)

  function clearInput(): void {
    switch (input.kind) {
      case WordPinFieldKind.Mounted:
        input.node.value = ''
        return
      case WordPinFieldKind.Detached:
        return
    }
  }

  // Teardown can still see the previous reactive stage during the same
  // render that removes this form. Release the WASM handle exactly once.
  let ownedSetup: NookWordPinSetup | false = false
  let closed = false
  function close(): void {
    if (closed) return
    closed = true
    clearInput()
    stage = { kind: WordPinStage.Closed }
    const setup = ownedSetup
    ownedSetup = false
    if (setup) setup.free()
  }

  function cancel(): void {
    if (closed) return
    close()
    onCancel()
  }

  function hide(): void {
    switch (document.visibilityState) {
      case 'visible':
        return
      case 'hidden':
        break
    }
    switch (stage.kind) {
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
        return cancel()
      case WordPinStage.Unlocking:
        return clearInput()
      case WordPinStage.Submitting:
      case WordPinStage.Closed:
        return
    }
  }

  function reveal(setup: NookWordPinSetup): void {
    if (closed) return setup.free()
    switch (stage.kind) {
      case WordPinStage.Generating:
        ownedSetup = setup
        stage = { kind: WordPinStage.Revealing, setup }
        return
      case WordPinStage.Closed:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        setup.free()
    }
  }

  function generationFailed(): void {
    if (closed) return
    switch (stage.kind) {
      case WordPinStage.Generating:
        cancel()
        vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
        return
      case WordPinStage.Closed:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        return
    }
  }

  async function generate(): Promise<void> {
    try {
      const result = await new DeviceProtectionActions(vault).beginWordPin()
      result.match(reveal, generationFailed)
    } catch {
      generationFailed()
    }
  }

  onMount(() => {
    switch (operation) {
      case WordPinOperation.Enroll:
        void generate()
        break
      case WordPinOperation.Unlock:
        stage = { kind: WordPinStage.Unlocking }
        break
    }
    return close
  })

  function confirmWords(): void {
    switch (stage.kind) {
      case WordPinStage.Revealing:
        stage = {
          kind: WordPinStage.Confirming,
          setup: stage.setup,
          check: WordPinCheck.Unchecked,
        }
        return
      case WordPinStage.Closed:
      case WordPinStage.Generating:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        return
    }
  }

  /** Show the same words again; the setup is kept, only the entry is cleared. */
  function showWordsAgain(): void {
    switch (stage.kind) {
      case WordPinStage.Confirming:
        clearInput()
        missing = false
        stage = { kind: WordPinStage.Revealing, setup: stage.setup }
        void focusAfterRender(field + '-heading')
        return
      case WordPinStage.Closed:
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        return
    }
  }

  function finishEnrollment(): void {
    switch (stage.kind) {
      case WordPinStage.Submitting:
        return cancel()
      case WordPinStage.Closed:
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Unlocking:
        return
    }
  }

  function attachInput(node: HTMLInputElement) {
    const mounted: WordPinField = { kind: WordPinFieldKind.Mounted, node }
    input = mounted
    node.focus()
    return () => {
      node.value = ''
      switch (input) {
        case mounted:
          input = { kind: WordPinFieldKind.Detached }
      }
    }
  }

  /** The typed words and the setup they are checked against. */
  type TypedEntry = {
    readonly node: HTMLInputElement
    readonly setup: NookWordPinSetup
  }

  /** A typed entry that differs keeps the setup and the field's focus; only
   * a matching entry spends the single-use setup. */
  async function confirmEntry({ node, setup }: TypedEntry): Promise<void> {
    const pin = node.value
    node.value = ''
    switch (setup.check_entry(pin)) {
      case NookWordPinEntry.Differs:
        stage = { kind: WordPinStage.Confirming, setup, check: WordPinCheck.Differs }
        await tick()
        node.focus()
        return
      case NookWordPinEntry.Matches:
        break
    }
    const request: WordPinRequest = {
      operation: WordPinOperation.Enroll,
      setup,
      pin,
      initializeSession,
    }
    // The enrollment request now owns the single-use setup.
    ownedSetup = false
    stage = { kind: WordPinStage.Submitting }
    await onSubmit(request)
    finishEnrollment()
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    switch (input.kind) {
      case WordPinFieldKind.Detached:
        return
      case WordPinFieldKind.Mounted:
        break
    }
    const node = input.node
    switch (stage.kind) {
      case WordPinStage.Confirming: {
        const entry: TypedEntry = { node, setup: stage.setup }
        return confirmEntry(entry)
      }
      case WordPinStage.Unlocking: {
        const pin = node.value
        node.value = ''
        const request: WordPinRequest = {
          operation: WordPinOperation.Unlock,
          pin,
          initializeSession,
        }
        await onSubmit(request)
        node.focus()
        return
      }
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Submitting:
      case WordPinStage.Closed:
        return
    }
  }

  const heading = $derived(
    vault.t(
      !enrolling
        ? I18N_KEYS.DeviceProtectionWordPinTitle
        : stage.kind === WordPinStage.Revealing || stage.kind === WordPinStage.Generating
          ? I18N_KEYS.DeviceProtectionWordPinRevealTitle
          : I18N_KEYS.DeviceProtectionWordPinConfirmTitle,
    ),
  )
  const summary = $derived(
    enrolling && stage.kind === WordPinStage.Revealing
      ? vault.t(I18N_KEYS.DeviceProtectionWordPinRevealInstruction)
      : '',
  )
  const confirming = $derived(
    stage.kind === WordPinStage.Confirming || stage.kind === WordPinStage.Submitting,
  )
  const meter = $derived.by(() => {
    const position: SetupMeterPosition = { current: confirming ? 2 : 1, total: 2 }
    return setupMeter(position)
  })
</script>

<svelte:document onvisibilitychange={hide} />

{#snippet wordSlots(setup: NookWordPinSetup)}
  <ol
    class="word-slots"
    aria-label={vault.t(I18N_KEYS.DeviceProtectionWordPinWordList)}
    data-testid="device-protection-word-pin-words"
    translate="no"
    dir="ltr"
  >
    {#each setup.words().split(' ') as word, index (index)}
      <li>{word}</li>
    {/each}
  </ol>
  <p class="disclosure">{vault.t(I18N_KEYS.DeviceProtectionWordPinRevealDisclosure)}</p>
{/snippet}

{#snippet entryForm()}
  <form id={formId} class="grid gap-2" onsubmit={submit} autocomplete="off">
    <Label for={field} variant="block">
      {vault.t(
        enrolling
          ? I18N_KEYS.DeviceProtectionWordPinConfirmInput
          : I18N_KEYS.DeviceProtectionWordPinInput,
      )}
    </Label>
    <Input
      id={field}
      class="min-h-12 text-base"
      type="password"
      ownership={InputOwnership.DOM}
      {@attach attachInput}
      autocomplete="off"
      autocapitalize="none"
      spellcheck={false}
      disabled={saving}
      required
      oninvalid={(event: Event) => {
        event.preventDefault()
        missing = true
        if (event.currentTarget instanceof HTMLInputElement) event.currentTarget.focus()
      }}
      oninput={() => {
        missing = false
        if (stage.kind === WordPinStage.Confirming && mismatch)
          stage = { ...stage, check: WordPinCheck.Unchecked }
      }}
      aria-invalid={missing || mismatch}
      {...missing || mismatch ? { 'aria-describedby': mismatchId } : {}}
      data-testid="device-protection-word-pin-input"
    />
    {#if missing || mismatch}
      <p
        id={mismatchId}
        class="mismatch"
        role="alert"
        data-testid={missing ? 'device-protection-word-pin-required' : 'device-protection-word-pin-mismatch'}
      >
        {vault.t(missing ? I18N_KEYS.DeviceProtectionWordPinRequired : I18N_KEYS.DeviceProtectionWordPinMismatch)}
      </p>
    {/if}
    {#if !enrolling}
      <Button
        class="h-auto min-h-12 whitespace-normal py-2"
        type="submit"
        disabled={vault.isVerifying}
        data-testid="device-protection-word-pin-unlock"
      >
        {vault.t(
          vault.isVerifying
            ? I18N_KEYS.DeviceProtectionWordPinBusy
            : I18N_KEYS.DeviceProtectionWordPinUnlock,
        )}
      </Button>
    {/if}
  </form>
{/snippet}

{#snippet lead()}
  {#if stage.kind === WordPinStage.Revealing}
    <Button
      variant={shell ? 'setup' : 'default'}
      class="setup-primary-lead flex h-auto min-h-12 w-full items-center justify-center gap-2.5 whitespace-normal"
      data-testid="device-protection-word-pin-continue"
      onclick={confirmWords}
    >{vault.t(I18N_KEYS.DeviceProtectionWordPinWritten)}</Button>
  {:else if confirming}
    <Button
      variant={shell ? 'setup' : 'default'}
      class="setup-primary-lead flex h-auto min-h-12 w-full items-center justify-center gap-2.5 whitespace-normal"
      type="submit"
      form={formId}
      disabled={saving}
      aria-live="polite"
      data-testid="device-protection-word-pin-confirm"
    >
      {#if saving}
        <LoaderCircle class="shrink-0 motion-safe:animate-spin" size={20} aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionWordPinTurningOn)}
      {:else}
        {vault.t(I18N_KEYS.DeviceProtectionWordPinTurnOn)}
      {/if}
    </Button>
    <Button
      variant="plain"
      class="inline-flex min-h-11 w-full items-center justify-center gap-2 rounded-[var(--button-radius-compact)] border-2 border-dotted border-foreground/60 px-3 py-2 text-sm font-medium text-foreground hover:border-foreground hover:bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground disabled:opacity-55"
      disabled={saving}
      data-testid="device-protection-word-pin-show-again"
      onclick={showWordsAgain}
    >
      <Eye size={18} aria-hidden="true" />
      {vault.t(I18N_KEYS.DeviceProtectionWordPinShowAgain)}
    </Button>
  {/if}
{/snippet}

{#snippet content()}
  {#if stage.kind === WordPinStage.Generating}
    <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
  {:else if stage.kind === WordPinStage.Revealing}
    {@render wordSlots(stage.setup)}
  {:else if confirming || stage.kind === WordPinStage.Unlocking}
    {@render entryForm()}
  {/if}
{/snippet}

{#if shell}
  <SetupShell
    {vault}
    target={SetupDiagramTarget.Device}
    welcome
    testId="device-protection-word-pin"
    titleId={field + '-heading'}
    title={heading}
    {summary}
    {meter}
  >
    {#snippet back()}
      {#if confirming}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="device-protection-word-pin-back"
          disabled={saving}
          onBack={showWordsAgain}
        />
      {:else}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="device-protection-word-pin-cancel"
          disabled={vault.isVerifying}
          onBack={cancel}
        />
      {/if}
    {/snippet}
    {@render content()}
    {#snippet dock()}{@render lead()}{/snippet}
  </SetupShell>
{:else}
  <div class="word-pin grid min-w-0 gap-4 text-start">
    <h2 id={field + '-heading'} tabindex="-1" class="text-xl font-semibold leading-tight">{heading}</h2>
    {#if summary}<p class="text-sm text-muted-foreground">{summary}</p>{/if}
    {@render content()}
    {#if enrolling}
      <div class="grid gap-1">
        {@render lead()}
        <Button class="min-h-12" variant="ghost" disabled={vault.isVerifying} onclick={cancel}
          data-testid="device-protection-word-pin-cancel">
          {vault.t(I18N_KEYS.DeviceProtectionWordPinCancel)}
        </Button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .word-slots {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
    counter-reset: word;
  }
  .word-slots li {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    min-width: 0;
    padding: 0.5rem 0.875rem;
    border-radius: var(--button-radius-compact);
    background: var(--recess);
    color: var(--foreground);
    font-size: 1.0625rem;
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
    counter-increment: word;
  }
  .word-slots li::before {
    content: counter(word);
    flex: none;
    min-width: 2ch;
    color: var(--muted-foreground);
    font: 500 0.75rem/1 var(--font-mono);
  }
  .disclosure {
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.45;
    text-wrap: pretty;
  }
  .mismatch {
    color: var(--destructive);
    font-size: 0.875rem;
    line-height: 1.4;
  }
  .word-pin h2 {
    padding-inline: var(--word-pin-heading-inset, 0);
    text-align: center;
  }
</style>
