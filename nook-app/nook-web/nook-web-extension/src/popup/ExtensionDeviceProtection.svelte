<!--
The extension's device-protection ceremony, shared by the Nook tab and the
side panel. Offer a generated device passphrase only during new key setup. Existing keys
unlock with their original protection. When the browser's passkey picker
closes without a passkey, the person can choose to create one or look again.
The ceremony never starts creating one by itself. It asks through the
browser's plain picker only: Brave crashes on an immediate (uiMode) passkey
request. Each surface frames this ceremony with its own heading art; the
controls, messages and Rust/WASM calls live here once.
-->
<script lang="ts">
  import { onDestroy } from 'svelte'
  import GeneratedPassphrase from '../../../nook-web-shared/src/vault-app/lib/components/GeneratedPassphrase.svelte'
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
    DevicePassphraseFieldKind,
    DevicePassphrasePage,
    DevicePassphraseStep,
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

  type DevicePassphraseSetup =
    | { readonly kind: DevicePassphraseStep.Inactive }
    | {
        readonly kind: DevicePassphraseStep.Display
        readonly words: string
        readonly expiry: ReturnType<typeof setTimeout>
      }
    | {
        readonly kind: DevicePassphraseStep.Confirm
        readonly expiry: ReturnType<typeof setTimeout>
      }

  type DevicePassphraseField =
    | { readonly kind: DevicePassphraseFieldKind.Detached }
    | {
        readonly kind: DevicePassphraseFieldKind.Mounted
        readonly node: HTMLInputElement
      }

  let devicePassphrase = $state.raw<DevicePassphraseSetup>({
    kind: DevicePassphraseStep.Inactive,
  })
  let pinInput: DevicePassphraseField = {
    kind: DevicePassphraseFieldKind.Detached,
  }
  let page: DevicePassphrasePage = DevicePassphrasePage.Active

  function attachPinInput(node: HTMLInputElement) {
    pinInput = { kind: DevicePassphraseFieldKind.Mounted, node }
    node.focus()
    return () => {
      node.value = ''
      pinInput = { kind: DevicePassphraseFieldKind.Detached }
    }
  }

  function clearPinField(): void {
    switch (pinInput.kind) {
      case DevicePassphraseFieldKind.Detached:
        return
      case DevicePassphraseFieldKind.Mounted:
        pinInput.node.value = ''
    }
  }

  function hideDevicePassphrase(): void {
    switch (document.visibilityState) {
      case 'visible':
        return
      case 'hidden':
        clearPinField()
        switch (activity) {
          case DeviceProtectionActivity.Pending:
            return
          case DeviceProtectionActivity.Idle:
            leaveDevicePassphrase()
        }
    }
  }

  function leaveDevicePassphrase(): void {
    switch (devicePassphrase.kind) {
      case DevicePassphraseStep.Inactive:
        clearPinField()
        return
      case DevicePassphraseStep.Display:
      case DevicePassphraseStep.Confirm:
        cancelDevicePassphrase()
    }
  }

  function clearDevicePassphrase(): void {
    clearPinField()
    switch (devicePassphrase.kind) {
      case DevicePassphraseStep.Inactive:
        return
      case DevicePassphraseStep.Display:
      case DevicePassphraseStep.Confirm:
        clearTimeout(devicePassphrase.expiry)
        devicePassphrase = { kind: DevicePassphraseStep.Inactive }
    }
  }

  function cancelDevicePassphrase(): void {
    clearDevicePassphrase()
    void Effect.runPromise(
      Effect.result(
        Effect.tryPromise(() =>
          extensionWasmRuntime.cancelDevicePassphraseSetup(),
        ),
      ),
    )
  }

  onDestroy(() => {
    page = DevicePassphrasePage.Disposed
    leaveDevicePassphrase()
  })

  async function beginDevicePassphrase(): Promise<void> {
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
        Effect.tryPromise(() =>
          extensionWasmRuntime.beginDevicePassphraseSetup(),
        ),
      ),
    )
    activity = DeviceProtectionActivity.Idle
    switch (page) {
      case DevicePassphrasePage.Disposed:
        return cancelDevicePassphrase()
      case DevicePassphrasePage.Active:
        break
    }
    switch (document.visibilityState) {
      case 'hidden':
        return cancelDevicePassphrase()
      case 'visible':
        break
    }
    switch (stage) {
      case DeviceProtectionStage.DevicePassphraseUnlock:
      case DeviceProtectionStage.PasskeyUnlock:
        return cancelDevicePassphrase()
      case DeviceProtectionStage.Setup:
        break
    }
    switch (result._tag) {
      case 'Success': {
        const expiry = setTimeout(() => {
          cancelDevicePassphrase()
          show(I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed)
        }, 5 * 60_000)
        devicePassphrase = {
          kind: DevicePassphraseStep.Display,
          words: result.success,
          expiry,
        }
        return
      }
      case 'Failure':
        cancelDevicePassphrase()
        show(I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed)
    }
  }

  function confirmDevicePassphrase(): void {
    switch (devicePassphrase.kind) {
      case DevicePassphraseStep.Inactive:
      case DevicePassphraseStep.Confirm:
        return
      case DevicePassphraseStep.Display:
        devicePassphrase = {
          kind: DevicePassphraseStep.Confirm,
          expiry: devicePassphrase.expiry,
        }
    }
  }

  type DevicePassphraseAction = {
    readonly inputId: string
    readonly submitId: string
    readonly label: I18nKey
    readonly followUp: DeviceActionFollowUp
    readonly submit: (pin: string) => Promise<ExtensionSessionDeviceWire>
    readonly failure: () => void
  }

  function devicePassphraseAction(
    step: DevicePassphraseStep.Confirm | DevicePassphraseStep.Inactive,
  ): DevicePassphraseAction {
    switch (step) {
      case DevicePassphraseStep.Confirm:
        return {
          inputId: 'device-protection-device-passphrase-confirm',
          submitId: 'device-protection-device-passphrase-enable',
          label: I18N_KEYS.DeviceProtectionDevicePassphraseConfirm,
          followUp: DeviceActionFollowUp.Menu,
          submit: (pin) =>
            extensionWasmRuntime.finishDevicePassphraseSetup(pin),
          failure: () => {
            cancelDevicePassphrase()
            show(I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed)
          },
        }
      case DevicePassphraseStep.Inactive:
        return {
          inputId: 'device-protection-device-passphrase-input',
          submitId: 'device-protection-device-passphrase-unlock',
          label: I18N_KEYS.DeviceProtectionDevicePassphraseUnlock,
          followUp: DeviceActionFollowUp.RefreshKeyring,
          submit: (pin) => extensionWasmRuntime.unlockDevicePassphrase(pin),
          failure: () =>
            show(I18N_KEYS.DeviceProtectionDevicePassphraseUnlockFailed),
        }
    }
  }

  async function submitDevicePassphrase(): Promise<void> {
    switch (activity) {
      case DeviceProtectionActivity.Pending:
        return
      case DeviceProtectionActivity.Idle:
        break
    }
    switch (pinInput.kind) {
      case DevicePassphraseFieldKind.Detached:
        return
      case DevicePassphraseFieldKind.Mounted:
        break
    }
    switch (devicePassphrase.kind) {
      case DevicePassphraseStep.Display:
        return
      case DevicePassphraseStep.Confirm:
        clearTimeout(devicePassphrase.expiry)
        break
      case DevicePassphraseStep.Inactive:
        break
    }
    const action = devicePassphraseAction(devicePassphrase.kind)
    const pin = pinInput.node.value
    pinInput.node.value = ''
    activity = DeviceProtectionActivity.Pending
    clearNotice()
    const result = await Effect.runPromise(
      Effect.result(Effect.tryPromise(() => action.submit(pin))),
    )
    clearDevicePassphrase()
    activity = DeviceProtectionActivity.Idle
    switch (page) {
      case DevicePassphrasePage.Disposed:
        return
      case DevicePassphrasePage.Active:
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
  const storageWarningId = $props.id()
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
    const step: CeremonyStep = {
      action: () =>
        extensionWasmRuntime.createExtensionPasskey(
          translatePlain(I18N_KEYS.DeviceProtectionPasskeyDefaultLabel),
        ),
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

<svelte:document onvisibilitychange={hideDevicePassphrase} />

{#if devicePassphrase.kind !== DevicePassphraseStep.Inactive || stage === DeviceProtectionStage.DevicePassphraseUnlock}
  <h1
    class="device-protection-title device-passphrase-title"
    data-testid="device-protection-title"
  >
    {#if stage === DeviceProtectionStage.DevicePassphraseUnlock}
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseUnlock)}
    {:else}
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseTitle)}
    {/if}
  </h1>
  {#if devicePassphrase.kind === DevicePassphraseStep.Display}
    <p class="description">
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseDescription)}
    </p>
    <GeneratedPassphrase
      words={devicePassphrase.words}
      label={translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseWordList)}
      testId="device-protection-device-passphrase-generated"
    />
    <Button
      variant="plain"
      data-testid="device-protection-device-passphrase-continue"
      onclick={confirmDevicePassphrase}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseContinue)}
    </Button>
  {:else}
    {@const action = devicePassphraseAction(devicePassphrase.kind)}
    <div class="field-group">
      <Label variant="plain" for="device-protection-device-passphrase">
        {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseInput)}
      </Label>
      <Input
        variant="plain"
        id="device-protection-device-passphrase"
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
                  void submitDevicePassphrase()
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
      onclick={() => void submitDevicePassphrase()}
    >
      {#if pending}
        {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseBusy)}
      {:else}
        {translatePlain(action.label)}
      {/if}
    </Button>
  {/if}
  {#if devicePassphrase.kind !== DevicePassphraseStep.Inactive}
    <Button
      variant="plain"
      class="secondary-button"
      disabled={pending}
      data-testid="device-protection-device-passphrase-cancel"
      onclick={cancelDevicePassphrase}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseCancel)}
    </Button>
  {/if}
{:else}
  <h1 class="device-protection-title" data-testid="device-protection-title">
    {translatePlain(DeviceProtectionCopy.title(copyRequest))}
  </h1>
  <p class="description">
    {translatePlain(DeviceProtectionCopy.description(copyRequest))}
  </p>

  {#if stage === DeviceProtectionStage.Setup}
    <p class="field-hint" id={storageWarningId}>
      {translatePlain(I18N_KEYS.DeviceProtectionModeAntiHackerDescription)}
    </p>
  {/if}
  {#if stage === DeviceProtectionStage.Setup && setupWorkflow === DeviceProtectionSetupWorkflow.Authenticate}
    <Button
      variant="plain"
      aria-disabled={pending}
      aria-busy={pending}
      aria-describedby={storageWarningId}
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
        aria-describedby={storageWarningId}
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
          aria-describedby={storageWarningId}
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
      data-testid="device-protection-device-passphrase-setup"
      disabled={pending}
      onclick={() => void beginDevicePassphrase()}
    >
      {translatePlain(I18N_KEYS.DeviceProtectionDevicePassphraseChoice)}
    </Button>
  {/if}
{/if}

{#snippet createControls(focusOnEnter: boolean)}
  <Button
    aria-describedby={storageWarningId}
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
{/snippet}

{#if purpose.kind === DeviceProtectionPurposeKind.KeyringKey && devicePassphrase.kind === DevicePassphraseStep.Inactive}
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
    {#if notice.key === I18N_KEYS.DeviceProtectionDevicePassphraseUnlockFailed || notice.key === I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed}
      <span data-testid="device-protection-device-passphrase-error"
        >{translateNotice(notice.key)}</span
      >
    {:else}
      {translateNotice(notice.key)}
    {/if}
  </p>
{/if}
