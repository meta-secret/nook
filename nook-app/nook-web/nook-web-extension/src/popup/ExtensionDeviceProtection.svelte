<!--
The extension's device-protection ceremony, shared by the Nook tab and the
side panel. Offer a generated word PIN only during new key setup. Existing keys
unlock with their original protection. When the browser's passkey picker
closes without a passkey, the person can choose to create one or look again.
The ceremony never starts creating one by itself. It asks through the
browser's plain picker only: Brave crashes on an immediate (uiMode) passkey
request. Each surface frames this ceremony with its own heading art; the
controls, messages and Rust/WASM calls live here once.
-->
<script lang="ts">
  import { onDestroy } from 'svelte'
  import { Button } from '../../../nook-web-shared/src/vault-app/lib/components/ui/button'
  import {
    Input,
    InputOwnership,
  } from '../../../nook-web-shared/src/vault-app/lib/components/ui/input'
  import { Label } from '../../../nook-web-shared/src/vault-app/lib/components/ui/label'
  import { Effect } from 'effect'
  import { Fingerprint, KeyRound } from '@lucide/svelte'
  import {
    I18N_KEYS,
    type I18nKey,
  } from '../../../nook-web-shared/src/generated/i18n-keys'
  import { DeviceProtectionSetupWorkflow } from '../../../nook-web-shared/src/vault-app/lib/components/device-protection-gate-state'
  import {
    type ExtensionI18n,
    ExtensionTranslationRequestKind,
    type ExtensionTranslationRequest,
    extensionLocaleCatalog,
  } from '../lib/i18n'
  import { PasskeyCeremonyFailure } from '../lib/passkey-ceremony-error'
  import type { MessageKey } from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
  import {
    DeviceMode,
    type DeviceProtectionStatus,
    type ExtensionSessionDeviceWire,
    extensionWasmRuntime,
  } from '../lib/nook-wasm'
  import {
    DeviceProtectionActivity,
    DeviceProtectionAttempt,
    DeviceProtectionCopy,
    DeviceProtectionFailureKind,
    DeviceProtectionFailureMap,
    DeviceProtectionFocus,
    DeviceProtectionNoticeKind,
    DeviceProtectionPurposeKind,
    DeviceProtectionStage,
    DeviceProtectionStageMap,
    WordPinFieldKind,
    WordPinPage,
    WordPinStep,
    KeyringKeyCancelOutcome,
    PasskeyNotAllowedMap,
    PasskeyNotAllowedOutcome,
    PasskeyNotAllowedReaction,
    type PasskeyNotAllowedRequest,
    type DeviceProtectionCopyRequest,
    type DeviceProtectionFailure,
    type DeviceProtectionFailureRequest,
    type DeviceProtectionNotice,
    type DeviceProtectionPurpose,
    type DeviceProtectionUnlock,
    type KeyringKeyCancel,
  } from './device-protection-ceremony'
  import { DeviceActionFollowUp } from './popup-app-state'

  type ExtensionDeviceProtectionProps = {
    readonly i18n: ExtensionI18n
    readonly status: DeviceProtectionStatus
    readonly purpose: DeviceProtectionPurpose
    readonly onunlocked: (unlock: DeviceProtectionUnlock) => void
  }

  type CeremonyStep = {
    readonly action: () => Promise<ExtensionSessionDeviceWire>
    readonly operation: DeviceProtectionFailureRequest['operation']
    readonly followUp: DeviceActionFollowUp
    readonly notAllowed: PasskeyNotAllowedReaction
  }

  /** A failed step and what it does when the browser did not let it
   * finish. */
  type CeremonyFailure = {
    readonly failure: DeviceProtectionFailure
    readonly reaction: PasskeyNotAllowedReaction
  }

  type CeremonyAttempt = Parameters<
    typeof Effect.tryPromise<
      ExtensionSessionDeviceWire,
      DeviceProtectionFailure
    >
  >[0]

  let { i18n, status, purpose, onunlocked }: ExtensionDeviceProtectionProps =
    $props()

  function initialWorkflow(): DeviceProtectionSetupWorkflow {
    return DeviceProtectionStageMap.initialWorkflow(purpose.kind)
  }

  type WordPinSetup =
    | { readonly kind: WordPinStep.Inactive }
    | {
        readonly kind: WordPinStep.Display
        readonly words: string
        readonly expiry: ReturnType<typeof setTimeout>
      }
    | {
        readonly kind: WordPinStep.Confirm
        readonly expiry: ReturnType<typeof setTimeout>
      }

  type WordPinField =
    | { readonly kind: WordPinFieldKind.Detached }
    | {
        readonly kind: WordPinFieldKind.Mounted
        readonly node: HTMLInputElement
      }

  let wordPin = $state.raw<WordPinSetup>({ kind: WordPinStep.Inactive })
  let pinInput: WordPinField = { kind: WordPinFieldKind.Detached }
  let page: WordPinPage = WordPinPage.Active

  function attachPinInput(node: HTMLInputElement) {
    pinInput = { kind: WordPinFieldKind.Mounted, node }
    node.focus()
    return () => {
      node.value = ''
      pinInput = { kind: WordPinFieldKind.Detached }
    }
  }

  function clearPinField(): void {
    switch (pinInput.kind) {
      case WordPinFieldKind.Detached:
        return
      case WordPinFieldKind.Mounted:
        pinInput.node.value = ''
    }
  }

  function hideWordPin(): void {
    switch (document.visibilityState) {
      case 'visible':
        return
      case 'hidden':
        clearPinField()
        switch (activity) {
          case DeviceProtectionActivity.Pending:
            return
          case DeviceProtectionActivity.Idle:
            leaveWordPin()
        }
    }
  }

  function leaveWordPin(): void {
    switch (wordPin.kind) {
      case WordPinStep.Inactive:
        clearPinField()
        return
      case WordPinStep.Display:
      case WordPinStep.Confirm:
        cancelWordPin()
    }
  }

  function clearWordPin(): void {
    clearPinField()
    switch (wordPin.kind) {
      case WordPinStep.Inactive:
        return
      case WordPinStep.Display:
      case WordPinStep.Confirm:
        clearTimeout(wordPin.expiry)
        wordPin = { kind: WordPinStep.Inactive }
    }
  }

  function cancelWordPin(): void {
    clearWordPin()
    void Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() => extensionWasmRuntime.cancelWordPinSetup()),
      ),
    )
  }

  onDestroy(() => {
    page = WordPinPage.Disposed
    leaveWordPin()
  })

  async function beginWordPin(): Promise<void> {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        break
    }
    clearNotice()
    activity = DeviceProtectionActivity.Pending
    const result = await Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() => extensionWasmRuntime.beginWordPinSetup()),
      ),
    )
    activity = DeviceProtectionActivity.Idle
    switch (page) {
      case WordPinPage.Disposed:
        return cancelWordPin()
      case WordPinPage.Active:
        break
    }
    switch (document.visibilityState) {
      case 'hidden':
        return cancelWordPin()
      case 'visible':
        break
    }
    switch (stage) {
      case DeviceProtectionStage.WordPinUnlock:
      case DeviceProtectionStage.PasskeyUnlock:
        return cancelWordPin()
      case DeviceProtectionStage.Setup:
        break
    }
    switch (result._tag) {
      case 'Success': {
        const expiry = setTimeout(() => {
          cancelWordPin()
          show(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
        }, 5 * 60_000)
        wordPin = { kind: WordPinStep.Display, words: result.success, expiry }
        return
      }
      case 'Failure':
        cancelWordPin()
        show(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
    }
  }

  function confirmWordPin(): void {
    switch (wordPin.kind) {
      case WordPinStep.Inactive:
      case WordPinStep.Confirm:
        return
      case WordPinStep.Display:
        wordPin = { kind: WordPinStep.Confirm, expiry: wordPin.expiry }
    }
  }

  type WordPinAction = {
    readonly inputId: string
    readonly submitId: string
    readonly label: I18nKey
    readonly followUp: DeviceActionFollowUp
    readonly submit: (pin: string) => Promise<ExtensionSessionDeviceWire>
    readonly failure: () => void
  }

  function wordPinAction(
    step: WordPinStep.Confirm | WordPinStep.Inactive,
  ): WordPinAction {
    switch (step) {
      case WordPinStep.Confirm:
        return {
          inputId: 'device-protection-word-pin-confirm',
          submitId: 'device-protection-word-pin-enable',
          label: I18N_KEYS.DeviceProtectionWordPinConfirm,
          followUp: DeviceActionFollowUp.Menu,
          submit: (pin) => extensionWasmRuntime.finishWordPinSetup(pin),
          failure: () => {
            cancelWordPin()
            show(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
          },
        }
      case WordPinStep.Inactive:
        return {
          inputId: 'device-protection-word-pin-input',
          submitId: 'device-protection-word-pin-unlock',
          label: I18N_KEYS.DeviceProtectionWordPinUnlock,
          followUp: DeviceActionFollowUp.RefreshKeyring,
          submit: (pin) => extensionWasmRuntime.unlockWordPin(pin),
          failure: () => show(I18N_KEYS.DeviceProtectionWordPinUnlockFailed),
        }
    }
  }

  async function submitWordPin(): Promise<void> {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        break
    }
    switch (pinInput.kind) {
      case WordPinFieldKind.Detached:
        return
      case WordPinFieldKind.Mounted:
        break
    }
    switch (wordPin.kind) {
      case WordPinStep.Display:
        return
      case WordPinStep.Confirm:
        clearTimeout(wordPin.expiry)
        break
      case WordPinStep.Inactive:
        break
    }
    const action = wordPinAction(wordPin.kind)
    const pin = pinInput.node.value
    pinInput.node.value = ''
    activity = DeviceProtectionActivity.Pending
    clearNotice()
    const result = await Effect.runPromise(
      Effect.result(Effect.tryPromise(() => action.submit(pin))),
    )
    clearWordPin()
    activity = DeviceProtectionActivity.Idle
    switch (page) {
      case WordPinPage.Disposed:
        return
      case WordPinPage.Active:
        break
    }
    switch (result._tag) {
      case 'Failure':
        action.failure()
        return
      case 'Success': {
        const unlock: DeviceProtectionUnlock = {
          device: result.success,
          followUp: action.followUp,
        }
        onunlocked(unlock)
      }
    }
  }

  let activity = $state<DeviceProtectionActivity>(DeviceProtectionActivity.Idle)
  let notice = $state<DeviceProtectionNotice>({
    kind: DeviceProtectionNoticeKind.None,
  })
  let setupWorkflow = $state<DeviceProtectionSetupWorkflow>(initialWorkflow())
  let passkeyLabel = $state('')
  let deviceMode = $state<DeviceMode>(DeviceMode.Standard)
  /** Both device modes, shown at once rather than behind a dropdown. */
  const deviceModeChoices = [
    {
      mode: DeviceMode.Standard,
      titleKey: I18N_KEYS.DeviceProtectionModeStandardTitle,
    },
    {
      mode: DeviceMode.AntiHacker,
      titleKey: I18N_KEYS.DeviceProtectionModeAntiHackerTitle,
    },
  ]
  let attempt = $state<DeviceProtectionAttempt>(DeviceProtectionAttempt.first())

  const stage = $derived(DeviceProtectionStageMap.from(status))
  const copyRequest = $derived<DeviceProtectionCopyRequest>({
    stage,
    purpose: purpose.kind,
    workflow: setupWorkflow,
  })
  const pending = $derived(activity === DeviceProtectionActivity.Pending)
  const focus = $derived(new DeviceProtectionFocus(attempt))

  function translatePlain(key: I18nKey): string {
    return i18n.t(extensionLocaleCatalog.plainExtensionTranslation(key))
  }

  /** The action's label, or the waiting label while it runs. */
  function actionLabel(key: I18nKey): string {
    switch (activity) {
      case DeviceProtectionActivity.Idle:
        return translatePlain(key)
      case DeviceProtectionActivity.Pending:
        return translatePlain(I18N_KEYS.DeviceProtectionAuthorizing)
    }
  }

  function translateNotice(key: MessageKey): string {
    const request: ExtensionTranslationRequest = {
      kind: ExtensionTranslationRequestKind.Selected,
      key,
    }
    return i18n.t(request)
  }

  function show(key: MessageKey): void {
    notice = { kind: DeviceProtectionNoticeKind.Shown, key }
  }

  /** Leaves an empty notice alone, so focus attachments do not re-run. */
  function clearNotice(): void {
    switch (notice.kind) {
      case DeviceProtectionNoticeKind.None:
        return
      case DeviceProtectionNoticeKind.Shown:
        notice = { kind: DeviceProtectionNoticeKind.None }
    }
  }

  function present(ceremonyFailure: CeremonyFailure): void {
    const { failure, reaction } = ceremonyFailure
    switch (failure.kind) {
      case DeviceProtectionFailureKind.Message:
        show(failure.message)
        return
      case DeviceProtectionFailureKind.NotAllowed:
        break
    }
    const notAllowed: PasskeyNotAllowedRequest = {
      reaction,
      workflow: setupWorkflow,
    }
    switch (PasskeyNotAllowedMap.outcome(notAllowed)) {
      case PasskeyNotAllowedOutcome.ShowChoice:
        setupWorkflow = DeviceProtectionSetupWorkflow.NotFound
        return
      case PasskeyNotAllowedOutcome.ShowNotice:
        show(failure.message)
    }
  }

  async function run(step: CeremonyStep): Promise<void> {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        break
    }
    activity = DeviceProtectionActivity.Pending
    clearNotice()
    const ceremonyAttempt: CeremonyAttempt = {
      try: () => step.action(),
      catch: (caught) => {
        const request: DeviceProtectionFailureRequest = {
          reported: PasskeyCeremonyFailure.reported(caught),
          operation: step.operation,
        }
        return DeviceProtectionFailureMap.from(request)
      },
    }
    const outcome = await Effect.runPromise(
      Effect.result(Effect.tryPromise(ceremonyAttempt)),
    )
    activity = DeviceProtectionActivity.Idle
    switch (outcome._tag) {
      case 'Success': {
        const unlock: DeviceProtectionUnlock = {
          device: outcome.success,
          followUp: step.followUp,
        }
        onunlocked(unlock)
        return
      }
      case 'Failure': {
        attempt = attempt.next()
        const ceremonyFailure: CeremonyFailure = {
          failure: outcome.failure,
          reaction: step.notAllowed,
        }
        present(ceremonyFailure)
      }
    }
  }

  function useExistingPasskey(): void {
    const step: CeremonyStep = {
      action: () => extensionWasmRuntime.recoverExtensionPasskey(),
      operation: 'recover',
      followUp: DeviceActionFollowUp.Menu,
      notAllowed: PasskeyNotAllowedReaction.OfferChoice,
    }
    void run(step)
  }

  function createPasskey(): void {
    const createArgs: Parameters<
      typeof extensionWasmRuntime.createExtensionPasskey
    >[0] = { passkeyLabel, deviceMode }
    const step: CeremonyStep = {
      action: () => extensionWasmRuntime.createExtensionPasskey(createArgs),
      operation: 'create',
      followUp: DeviceActionFollowUp.Menu,
      notAllowed: PasskeyNotAllowedReaction.Notice,
    }
    void run(step)
  }

  function unlockPasskey(): void {
    const step: CeremonyStep = {
      action: () => extensionWasmRuntime.unlockExtensionPasskey(),
      operation: 'unlock',
      followUp: DeviceActionFollowUp.RefreshKeyring,
      notAllowed: PasskeyNotAllowedReaction.Notice,
    }
    void run(step)
  }

  function chooseWorkflow(workflow: DeviceProtectionSetupWorkflow): void {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        setupWorkflow = workflow
        clearNotice()
    }
  }

  function cancelKeyringKey(): void {
    switch (purpose.kind) {
      case DeviceProtectionPurposeKind.ExtensionKey:
        return
      case DeviceProtectionPurposeKind.KeyringKey:
        void runCancel(purpose.cancel)
    }
  }

  async function runCancel(cancel: KeyringKeyCancel): Promise<void> {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        break
    }
    activity = DeviceProtectionActivity.Pending
    clearNotice()
    const cancelled = await cancel()
    activity = DeviceProtectionActivity.Idle
    switch (cancelled) {
      case KeyringKeyCancelOutcome.Cancelled:
        return
      case KeyringKeyCancelOutcome.Failed:
        show(I18N_KEYS.ExtensionCompanionConnectIdentityFailed)
    }
  }
</script>

<svelte:document onvisibilitychange={hideWordPin} />

{#if wordPin.kind !== WordPinStep.Inactive || stage === DeviceProtectionStage.WordPinUnlock}
  <h1
    class="device-protection-title word-pin-title"
    data-testid="device-protection-title"
  >
    {#if stage === DeviceProtectionStage.WordPinUnlock}
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinUnlock)}
    {:else}
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinTitle)}
    {/if}
  </h1>
  {#if wordPin.kind === WordPinStep.Display}
    <p class="description">
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinDescription)}
    </p>
    <strong data-testid="device-protection-word-pin-generated"
      >{wordPin.words}</strong
    >
    <Button
      variant="plain"
      data-testid="device-protection-word-pin-continue"
      onclick={confirmWordPin}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinContinue)}
    </Button>
  {:else}
    {@const action = wordPinAction(wordPin.kind)}
    <div class="field-group">
      <Label variant="plain" for="device-protection-word-pin">
        {translatePlain(I18N_KEYS.DeviceProtectionWordPinInput)}
      </Label>
      <Input
        variant="plain"
        id="device-protection-word-pin"
        type="password"
        autocomplete="off"
        autocapitalize="none"
        spellcheck={false}
        ownership={InputOwnership.DOM}
        {@attach attachPinInput}
        readonly={pending}
        data-testid={action.inputId}
        onkeydown={(event: KeyboardEvent) => {
          switch (event.key) {
            case 'Enter':
              switch (event.isComposing) {
                case true:
                  return
                case false:
                  event.preventDefault()
                  void submitWordPin()
              }
          }
        }}
      />
    </div>
    <Button
      variant="plain"
      disabled={pending}
      aria-busy={pending}
      data-testid={action.submitId}
      onclick={() => void submitWordPin()}
    >
      {#if pending}
        {translatePlain(I18N_KEYS.DeviceProtectionWordPinBusy)}
      {:else}
        {translatePlain(action.label)}
      {/if}
    </Button>
  {/if}
  {#if wordPin.kind !== WordPinStep.Inactive}
    <Button
      variant="plain"
      class="secondary-button"
      disabled={pending}
      data-testid="device-protection-word-pin-cancel"
      onclick={cancelWordPin}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinCancel)}
    </Button>
  {/if}
{:else}
  <h1 class="device-protection-title" data-testid="device-protection-title">
    {translatePlain(DeviceProtectionCopy.title(copyRequest))}
  </h1>
  <p class="description">
    {translatePlain(DeviceProtectionCopy.description(copyRequest))}
  </p>

  {#if stage === DeviceProtectionStage.Setup && setupWorkflow === DeviceProtectionSetupWorkflow.Authenticate}
    <Button
      variant="plain"
      aria-disabled={pending}
      aria-busy={pending}
      data-testid="device-protection-use-existing-choice"
      onclick={useExistingPasskey}
    >
      <Fingerprint size={16} aria-hidden="true" />
      {actionLabel(I18N_KEYS.ExtensionDeviceSetupUsePasskey)}
    </Button>
    <Button
      variant="plain"
      class="secondary-button"
      aria-disabled={pending}
      data-testid="device-protection-create-new-choice"
      onclick={() => chooseWorkflow(DeviceProtectionSetupWorkflow.Create)}
    >
      <KeyRound size={16} aria-hidden="true" />
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupCreateOne)}
    </Button>
  {:else if stage === DeviceProtectionStage.Setup && setupWorkflow === DeviceProtectionSetupWorkflow.NotFound}
    <!-- No passkey came back: creating one is the way on, so its controls
       are here at once instead of behind another choice. -->
    {@render createControls(true)}
    <p class="alternative-line">
      {translatePlain(I18N_KEYS.ExtensionDeviceSetupPasskeyElsewhere)}
      <Button
        variant="plain"
        class="link-button"
        aria-disabled={pending}
        aria-busy={pending}
        data-testid="device-protection-use-existing-choice"
        onclick={useExistingPasskey}
      >
        {actionLabel(I18N_KEYS.ExtensionDeviceSetupUseExisting)}
      </Button>
    </p>
  {:else if stage === DeviceProtectionStage.Setup}
    {@render createControls(false)}
    {#if purpose.kind === DeviceProtectionPurposeKind.ExtensionKey}
      <p class="alternative-line">
        {translatePlain(I18N_KEYS.ExtensionDeviceSetupHavePasskey)}
        <Button
          variant="plain"
          class="link-button"
          aria-disabled={pending}
          data-testid="device-protection-use-existing-choice"
          onclick={useExistingPasskey}
        >
          {translatePlain(I18N_KEYS.ExtensionDeviceSetupUseExisting)}
        </Button>
      </p>
    {/if}
  {:else}
    <Button
      variant="plain"
      aria-disabled={pending}
      aria-busy={pending}
      data-testid="device-protection-unlock-btn"
      onclick={unlockPasskey}
      {@attach focus.enter}
    >
      <Fingerprint size={16} aria-hidden="true" />
      {actionLabel(I18N_KEYS.ExtensionDeviceSetupUnlockAction)}
    </Button>
  {/if}

  {#if stage === DeviceProtectionStage.Setup}
    <Button
      variant="plain"
      class="secondary-button"
      data-testid="device-protection-word-pin-setup"
      disabled={pending}
      onclick={() => void beginWordPin()}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionWordPinChoice)}
    </Button>
  {/if}
{/if}

{#snippet createControls(focusOnEnter: boolean)}
  <Button
    variant="plain"
    aria-disabled={pending}
    aria-busy={pending}
    data-testid="device-protection-setup-btn"
    onclick={createPasskey}
    {@attach focusOnEnter && focus.enter}
  >
    <KeyRound size={16} aria-hidden="true" />
    {actionLabel(I18N_KEYS.ExtensionDeviceSetupCreateAction)}
  </Button>
  <details class="setup-options">
    <summary>{translatePlain(I18N_KEYS.ExtensionDeviceSetupOptions)}</summary>
    <div class="field-group">
      <span class="field-label">
        {translatePlain(I18N_KEYS.DeviceProtectionModeGroupLabel)}
      </span>
      <div
        class="mode-choices"
        role="radiogroup"
        aria-label={translatePlain(I18N_KEYS.DeviceProtectionModeGroupLabel)}
        data-testid="device-mode-select"
      >
        {#each deviceModeChoices as choice (choice.mode)}
          <Button
            variant="plain"
            role="radio"
            class="mode-choice"
            aria-checked={deviceMode === choice.mode}
            disabled={pending}
            data-testid="device-mode-{choice.mode}"
            onclick={() => (deviceMode = choice.mode)}
          >
            {translatePlain(choice.titleKey)}
          </Button>
        {/each}
      </div>
      <p class="field-hint">
        {#if deviceMode === DeviceMode.Standard}
          {translatePlain(I18N_KEYS.DeviceProtectionModeStandardDescription)}
        {:else}
          {translatePlain(I18N_KEYS.DeviceProtectionModeAntiHackerDescription)}
        {/if}
      </p>
    </div>
    <div class="field-group">
      <Label variant="plain" for="device-protection-label">
        {translatePlain(I18N_KEYS.DeviceProtectionPasskeyLabel)}
      </Label>
      <Input
        variant="plain"
        id="device-protection-label"
        type="text"
        autocomplete="off"
        placeholder={translatePlain(
          I18N_KEYS.DeviceProtectionPasskeyLabelPlaceholder,
        )}
        bind:value={passkeyLabel}
        readonly={pending}
        data-testid="device-protection-label-input"
      />
    </div>
  </details>
{/snippet}

{#if purpose.kind === DeviceProtectionPurposeKind.KeyringKey && wordPin.kind === WordPinStep.Inactive}
  <Button
    variant="plain"
    class="secondary-button"
    aria-disabled={pending}
    data-testid="keyring-key-cancel"
    onclick={cancelKeyringKey}
  >
    {translatePlain(I18N_KEYS.ExtensionDeviceSetupIdentityKeyCancel)}
  </Button>
{/if}

{#if notice.kind === DeviceProtectionNoticeKind.Shown}
  <p class="error-message" role="alert" data-testid="device-protection-error">
    {#if notice.key === I18N_KEYS.DeviceProtectionWordPinUnlockFailed || notice.key === I18N_KEYS.DeviceProtectionWordPinSetupFailed}
      <span data-testid="device-protection-word-pin-error"
        >{translateNotice(notice.key)}</span
      >
    {:else}
      {translateNotice(notice.key)}
    {/if}
  </p>
{/if}
