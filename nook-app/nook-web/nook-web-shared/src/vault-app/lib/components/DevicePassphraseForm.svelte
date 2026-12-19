<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { Eye, LoaderCircle } from '@lucide/svelte'
  import { focusAfterRender } from './login/focus-after-render'
  import SetupDockBack from './login/SetupDockBack.svelte'
  import SetupShell from './login/SetupShell.svelte'
  import { SetupDiagramTarget } from './login/setup-detail'
  import { setupMeter, type SetupMeterPosition } from './login/setup-shell'
  import { NookDevicePassphraseEntry, type NookDevicePassphraseSetup } from '$app-wasm'
  import {
    DevicePassphraseCheck,
    DevicePassphraseStage,
    DevicePassphraseFieldKind,
    type DevicePassphraseField,
    type DevicePassphraseFormState,
  } from './device-passphrase-state'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { InputOwnership } from '$lib/components/ui/input/input-ownership'
  import { Label } from '$lib/components/ui/label'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    DeviceProtectionActions,
    DevicePassphraseOperation,
    type DevicePassphraseRequest,
  } from '$lib/vault/device-protection.svelte'

  let { vault, operation, initializeSession, onSubmit, onCancel, welcome = false }: {
    welcome?: boolean
    vault: VaultState
    operation: DevicePassphraseOperation
    initializeSession: boolean
    onSubmit: (request: DevicePassphraseRequest) => Promise<void>
    onCancel: () => void
  } = $props()

  const field = $props.id()
  const formId = field + '-form'
  const mismatchId = field + '-mismatch'
  let input: DevicePassphraseField = { kind: DevicePassphraseFieldKind.Detached }
  const enrolling = $derived(operation === DevicePassphraseOperation.Enroll)
  const shell = $derived(welcome && enrolling)
  let stage = $state.raw<DevicePassphraseFormState>({ kind: DevicePassphraseStage.Generating })
  let missing = $state(false)
  const mismatch = $derived(
    stage.kind === DevicePassphraseStage.Confirming && stage.check === DevicePassphraseCheck.Differs,
  )
  const saving = $derived(stage.kind === DevicePassphraseStage.Submitting || vault.isVerifying)

  function clearInput(): void {
    switch (input.kind) {
      case DevicePassphraseFieldKind.Mounted:
        input.node.value = ''
        return
      case DevicePassphraseFieldKind.Detached:
        return
    }
  }

  // Teardown can still see the previous reactive stage during the same
  // render that removes this form. Release the WASM handle exactly once.
  let ownedSetup: NookDevicePassphraseSetup | false = false
  let closed = false
  function close(): void {
    if (closed) return
    closed = true
    clearInput()
    stage = { kind: DevicePassphraseStage.Closed }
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
      case DevicePassphraseStage.Generating:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Confirming:
        return cancel()
      case DevicePassphraseStage.Unlocking:
        return clearInput()
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Closed:
        return
    }
  }

  function reveal(setup: NookDevicePassphraseSetup): void {
    if (closed) return setup.free()
    switch (stage.kind) {
      case DevicePassphraseStage.Generating:
        ownedSetup = setup
        stage = { kind: DevicePassphraseStage.Revealing, setup }
        return
      case DevicePassphraseStage.Closed:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Confirming:
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Unlocking:
        setup.free()
    }
  }

  function generationFailed(): void {
    if (closed) return
    switch (stage.kind) {
      case DevicePassphraseStage.Generating:
        cancel()
        vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed)
        return
      case DevicePassphraseStage.Closed:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Confirming:
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Unlocking:
        return
    }
  }

  async function generate(): Promise<void> {
    try {
      const result = await new DeviceProtectionActions(vault).beginDevicePassphrase()
      result.match(reveal, generationFailed)
    } catch {
      generationFailed()
    }
  }

  onMount(() => {
    switch (operation) {
      case DevicePassphraseOperation.Enroll:
        void generate()
        break
      case DevicePassphraseOperation.Unlock:
        stage = { kind: DevicePassphraseStage.Unlocking }
        break
    }
    return close
  })

  function confirmWords(): void {
    switch (stage.kind) {
      case DevicePassphraseStage.Revealing:
        stage = {
          kind: DevicePassphraseStage.Confirming,
          setup: stage.setup,
          check: DevicePassphraseCheck.Unchecked,
        }
        return
      case DevicePassphraseStage.Closed:
      case DevicePassphraseStage.Generating:
      case DevicePassphraseStage.Confirming:
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Unlocking:
        return
    }
  }

  /** Show the same words again; the setup is kept, only the entry is cleared. */
  function showWordsAgain(): void {
    switch (stage.kind) {
      case DevicePassphraseStage.Confirming:
        clearInput()
        missing = false
        stage = { kind: DevicePassphraseStage.Revealing, setup: stage.setup }
        void focusAfterRender(field + '-heading')
        return
      case DevicePassphraseStage.Closed:
      case DevicePassphraseStage.Generating:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Unlocking:
        return
    }
  }

  function finishEnrollment(): void {
    switch (stage.kind) {
      case DevicePassphraseStage.Submitting:
        return cancel()
      case DevicePassphraseStage.Closed:
      case DevicePassphraseStage.Generating:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Confirming:
      case DevicePassphraseStage.Unlocking:
        return
    }
  }

  function attachInput(node: HTMLInputElement) {
    const mounted: DevicePassphraseField = { kind: DevicePassphraseFieldKind.Mounted, node }
    input = mounted
    node.focus()
    return () => {
      node.value = ''
      switch (input) {
        case mounted:
          input = { kind: DevicePassphraseFieldKind.Detached }
      }
    }
  }

  /** The typed words and the setup they are checked against. */
  type TypedEntry = {
    readonly node: HTMLInputElement
    readonly setup: NookDevicePassphraseSetup
  }

  /** A typed entry that differs keeps the setup and the field's focus; only
   * a matching entry spends the single-use setup. */
  async function confirmEntry({ node, setup }: TypedEntry): Promise<void> {
    const pin = node.value
    node.value = ''
    switch (setup.check_entry(pin)) {
      case NookDevicePassphraseEntry.Differs:
        stage = { kind: DevicePassphraseStage.Confirming, setup, check: DevicePassphraseCheck.Differs }
        await tick()
        node.focus()
        return
      case NookDevicePassphraseEntry.Matches:
        break
    }
    const request: DevicePassphraseRequest = {
      operation: DevicePassphraseOperation.Enroll,
      setup,
      pin,
      initializeSession,
    }
    // The enrollment request now owns the single-use setup.
    ownedSetup = false
    stage = { kind: DevicePassphraseStage.Submitting }
    await onSubmit(request)
    finishEnrollment()
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    switch (input.kind) {
      case DevicePassphraseFieldKind.Detached:
        return
      case DevicePassphraseFieldKind.Mounted:
        break
    }
    const node = input.node
    switch (stage.kind) {
      case DevicePassphraseStage.Confirming: {
        const entry: TypedEntry = { node, setup: stage.setup }
        return confirmEntry(entry)
      }
      case DevicePassphraseStage.Unlocking: {
        const pin = node.value
        node.value = ''
        const request: DevicePassphraseRequest = {
          operation: DevicePassphraseOperation.Unlock,
          pin,
          initializeSession,
        }
        await onSubmit(request)
        node.focus()
        return
      }
      case DevicePassphraseStage.Generating:
      case DevicePassphraseStage.Revealing:
      case DevicePassphraseStage.Submitting:
      case DevicePassphraseStage.Closed:
        return
    }
  }

  const heading = $derived(
    vault.t(
      !enrolling
        ? I18N_KEYS.DeviceProtectionDevicePassphraseTitle
        : stage.kind === DevicePassphraseStage.Revealing || stage.kind === DevicePassphraseStage.Generating
          ? I18N_KEYS.DeviceProtectionDevicePassphraseRevealTitle
          : I18N_KEYS.DeviceProtectionDevicePassphraseConfirmTitle,
    ),
  )
  const summary = $derived(
    enrolling && stage.kind === DevicePassphraseStage.Revealing
      ? vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseRevealInstruction)
      : '',
  )
  const confirming = $derived(
    stage.kind === DevicePassphraseStage.Confirming || stage.kind === DevicePassphraseStage.Submitting,
  )
  const meter = $derived.by(() => {
    const position: SetupMeterPosition = { current: confirming ? 2 : 1, total: 2 }
    return setupMeter(position)
  })
</script>

<svelte:document onvisibilitychange={hide} />

{#snippet wordSlots(setup: NookDevicePassphraseSetup)}
  <ol
    class="word-slots"
    aria-label={vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseWordList)}
    data-testid="device-protection-device-passphrase-words"
    translate="no"
    dir="ltr"
  >
    {#each setup.words().split(' ') as word, index (index)}
      <li>{word}</li>
    {/each}
  </ol>
  <p class="disclosure">{vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseRevealDisclosure)}</p>
{/snippet}

{#snippet entryForm()}
  <form id={formId} class="grid gap-2" onsubmit={submit} autocomplete="off">
    <Label for={field} variant="block">
      {vault.t(
        enrolling
          ? I18N_KEYS.DeviceProtectionDevicePassphraseConfirmInput
          : I18N_KEYS.DeviceProtectionDevicePassphraseInput,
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
        if (stage.kind === DevicePassphraseStage.Confirming && mismatch)
          stage = { ...stage, check: DevicePassphraseCheck.Unchecked }
      }}
      aria-invalid={missing || mismatch}
      {...missing || mismatch ? { 'aria-describedby': mismatchId } : {}}
      data-testid="device-protection-device-passphrase-input"
    />
    {#if missing || mismatch}
      <p
        id={mismatchId}
        class="mismatch"
        role="alert"
        data-testid={missing ? 'device-protection-device-passphrase-required' : 'device-protection-device-passphrase-mismatch'}
      >
        {vault.t(missing ? I18N_KEYS.DeviceProtectionDevicePassphraseRequired : I18N_KEYS.DeviceProtectionDevicePassphraseMismatch)}
      </p>
    {/if}
    {#if !enrolling}
      <Button
        class="h-auto min-h-12 whitespace-normal py-2"
        type="submit"
        disabled={vault.isVerifying}
        data-testid="device-protection-device-passphrase-unlock"
      >
        {vault.t(
          vault.isVerifying
            ? I18N_KEYS.DeviceProtectionDevicePassphraseBusy
            : I18N_KEYS.DeviceProtectionDevicePassphraseUnlock,
        )}
      </Button>
    {/if}
  </form>
{/snippet}

{#snippet lead()}
  {#if stage.kind === DevicePassphraseStage.Revealing}
    <Button
      variant={shell ? 'setup' : 'default'}
      class="setup-primary-lead flex h-auto min-h-12 w-full items-center justify-center gap-2.5 whitespace-normal"
      data-testid="device-protection-device-passphrase-continue"
      onclick={confirmWords}
    >{vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseWritten)}</Button>
  {:else if confirming}
    <Button
      variant={shell ? 'setup' : 'default'}
      class="setup-primary-lead flex h-auto min-h-12 w-full items-center justify-center gap-2.5 whitespace-normal"
      type="submit"
      form={formId}
      disabled={saving}
      aria-live="polite"
      data-testid="device-protection-device-passphrase-confirm"
    >
      {#if saving}
        <LoaderCircle class="shrink-0 motion-safe:animate-spin" size={20} aria-hidden="true" />
        {vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseTurningOn)}
      {:else}
        {vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseTurnOn)}
      {/if}
    </Button>
    <Button
      variant="plain"
      class="inline-flex min-h-11 w-full items-center justify-center gap-2 rounded-[var(--button-radius-compact)] border-2 border-dotted border-foreground/60 px-3 py-2 text-sm font-medium text-foreground hover:border-foreground hover:bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground disabled:opacity-55"
      disabled={saving}
      data-testid="device-protection-device-passphrase-show-again"
      onclick={showWordsAgain}
    >
      <Eye size={18} aria-hidden="true" />
      {vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseShowAgain)}
    </Button>
  {/if}
{/snippet}

{#snippet content()}
  {#if stage.kind === DevicePassphraseStage.Generating}
    <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
  {:else if stage.kind === DevicePassphraseStage.Revealing}
    {@render wordSlots(stage.setup)}
  {:else if confirming || stage.kind === DevicePassphraseStage.Unlocking}
    {@render entryForm()}
  {/if}
{/snippet}

{#if shell}
  <SetupShell
    {vault}
    target={SetupDiagramTarget.Device}
    welcome
    testId="device-protection-device-passphrase"
    titleId={field + '-heading'}
    title={heading}
    {summary}
    {meter}
  >
    {#snippet back()}
      {#if confirming}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="device-protection-device-passphrase-back"
          disabled={saving}
          onBack={showWordsAgain}
        />
      {:else}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="device-protection-device-passphrase-cancel"
          disabled={vault.isVerifying}
          onBack={cancel}
        />
      {/if}
    {/snippet}
    {@render content()}
    {#snippet dock()}{@render lead()}{/snippet}
  </SetupShell>
{:else}
  <div class="device-passphrase grid min-w-0 gap-4 text-start">
    <h2 id={field + '-heading'} tabindex="-1" class="text-xl font-semibold leading-tight">{heading}</h2>
    {#if summary}<p class="text-sm text-muted-foreground">{summary}</p>{/if}
    {@render content()}
    {#if enrolling}
      <div class="grid gap-1">
        {@render lead()}
        <Button class="min-h-12" variant="ghost" disabled={vault.isVerifying} onclick={cancel}
          data-testid="device-protection-device-passphrase-cancel">
          {vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseCancel)}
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
  .device-passphrase h2 {
    padding-inline: var(--device-passphrase-heading-inset, 0);
    text-align: center;
  }
</style>
