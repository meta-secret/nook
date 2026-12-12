import { GoogleLoginContinuationMessageType } from '../../../../nook-web-shared/src/extension/google-login-continuation-messages'
import { Deferred, Effect, Fiber } from 'effect'
import { afterEach, expect, test, vi } from 'vitest'
import { BROWSER_MESSAGE_KEYS } from '../../../../nook-web-extension/src/lib/browser-message-keys'

const localStartup = vi.hoisted(() => ({ count: 0 }))
vi.mock('../../../../nook-web-shared/src/extension/companion-ready', () => {
  localStartup.count += 1
  return { companionWasmReady: Promise.resolve() }
})

vi.hoisted(() => {
  vi.stubGlobal('chrome', {
    i18n: { getMessage: (key: string) => key },
    runtime: {
      id: '',
      getURL: (path: string) => `chrome-extension://fixture/${path}`,
      onMessage: { addListener: () => {} },
    },
  })
  vi.stubGlobal('__NOOK_EXTENSION_DIAGNOSTICS_ENABLED__', false)
})
vi.mock(
  '../../../../nook-web-extension/src/content/autofill/companion-wasm-gate',
)

import { AutofillController } from '../../../../nook-web-extension/src/content/autofill'
import {
  focusedCredentialInteraction,
  focusedCredentialTargetSensor,
} from '../../../../nook-web-extension/src/content/autofill/focused-credential-interaction'
import { FocusedCredentialTargetKind } from '../../../../nook-web-extension/src/content/autofill/focused-credential-target'
import {
  autofillActivity,
  widgetState,
  WidgetCredentialActuation,
  WidgetHostKind,
} from '../../../../nook-web-extension/src/content/autofill/state'
import { authenticationWidgetPosition } from '../../../../nook-web-extension/src/content/autofill/widget-position'
import { workflowUi } from '../../../../nook-web-extension/src/content/autofill/workflow-ui'
import { PilotVaultConnectionKind } from '../../../../nook-web-extension/src/content/autofill/widget-presentation-state'
import {
  authenticationRuntimeTransport,
  RuntimeMessageDeliveryKind,
} from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmSessionMessage,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  classify_companion_authentication_workflow_facts,
  companion_authentication_workflow_match_kind,
  CompanionAuthenticationWorkflowMatchKind,
  AuthenticationWorkflowSnapshotResponseKind,
  FocusedCredentialOpportunity,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { FocusedFieldRecognitionOperation } from '../../../../nook-web-extension/src/offscreen/session-focused-field-recognition'
import {
  passwordFieldDiscovery,
  passwordFormInteraction,
} from '../../../../nook-web-shared/src/extension/password-forms'
import {
  loginSaveInteraction,
  PendingSaveOfferLoadKind,
} from '../../../../nook-web-extension/src/content/autofill/login-save'
import { recoveryCopyObservation } from '../../../../nook-web-extension/src/lib/backup-code-candidates'
import { pageQrCapture } from '../../../../nook-web-extension/src/lib/page-qr-capture'
import { authenticatorEnrollmentInteraction } from '../../../../nook-web-extension/src/content/enrollment-flow'

const lifecycleRequest: ConstructorParameters<typeof AutofillController>[0] = {
  autofillActivity,
}

test.each(['button', 'input'])(
  'an idle frame discovers a later %s without starting local WASM or walking the page',
  (tag) => {
    widgetState.clearRenderedWidget()
    const lifecycle = new AutofillController(lifecycleRequest)
    const schedule = vi
      .spyOn(lifecycle, 'requestSurface')
      .mockImplementation(() => {})
    const checkpoint = vi.spyOn(
      passwordFieldDiscovery,
      'pageHasManualCheckpoint',
    )
    const observer = new MutationObserver(() => {})
    const options: MutationObserverInit = { childList: true }
    observer.observe(document.body, options)
    expect(localStartup.count).toBe(0)
    const field = document.createElement(tag)
    if (field instanceof HTMLInputElement) field.type = 'password'
    if (field instanceof HTMLButtonElement) {
      const form = document.createElement('form')
      form.id = 'late-advance-owner'
      form.append(document.createElement('input'))
      document.body.append(form)
      observer.takeRecords()
      field.setAttribute('form', form.id)
    }
    document.body.append(field)
    lifecycle.handleMutations(observer.takeRecords())
    observer.disconnect()

    expect(schedule).toHaveBeenCalledOnce()
    expect(localStartup.count).toBe(0)
    expect(checkpoint).not.toHaveBeenCalled()
  },
)

test('delegated focus ignores a slider and respects widget dismissal', () => {
  const lifecycle = new AutofillController(lifecycleRequest)
  const schedule = vi
    .spyOn(lifecycle, 'requestSurface')
    .mockImplementation(() => {})
  const retain = vi.spyOn(focusedCredentialTargetSensor, 'retain')
  const input = document.createElement('input')
  input.type = 'range'
  input.addEventListener('focusin', lifecycle.observeField.bind(lifecycle))
  input.dispatchEvent(new Event('focusin'))
  const dismissed = widgetState.dismissed
  try {
    widgetState.dismissed = true
    input.type = 'password'
    input.dispatchEvent(new Event('focusin'))
    expect(retain).not.toHaveBeenCalled()
    expect(schedule).not.toHaveBeenCalled()
  } finally {
    widgetState.dismissed = dismissed
    retain.mockRestore()
  }
})

test('viewport work survives a modal move and ends when the modal is removed', () => {
  const lifecycle = new AutofillController(lifecycleRequest)
  vi.spyOn(lifecycle, 'requestSurface').mockImplementation(() => {})
  const modal = document.createElement('dialog')
  const host = document.createElement('aside')
  modal.append(host)
  document.body.append(modal)
  const mounted = widgetState.attachHost(host)
  authenticationWidgetPosition.watchViewport(mounted)
  const rect = vi.spyOn(host, 'getBoundingClientRect')
  const observer = new MutationObserver(() => {})
  const options: MutationObserverInit = { childList: true }
  observer.observe(document.body, options)
  try {
    modal.remove()
    document.body.append(modal)
    lifecycle.handleMutations(observer.takeRecords())
    window.dispatchEvent(new Event('resize'))
    expect(mounted.signal.aborted).toBe(false)
    expect(rect).toHaveBeenCalledOnce()

    const priorScan = autofillActivity.sequence
    modal.remove()
    lifecycle.handleMutations(observer.takeRecords())
    expect(autofillActivity.sequence).toBeGreaterThan(priorScan)
    expect(widgetState.host.kind).toBe(WidgetHostKind.Detached)
    expect(mounted.signal.aborted).toBe(true)
    window.dispatchEvent(new Event('resize'))
    document.body.dispatchEvent(new Event('scroll'))
    expect(rect).toHaveBeenCalledOnce()
  } finally {
    observer.disconnect()
  }
})

test('removes the live authentication widget as soon as a checkpoint appears', () => {
  const lifecycle = new AutofillController(lifecycleRequest)
  const schedule = vi
    .spyOn(lifecycle, 'requestSurface')
    .mockImplementation(() => {})
  const host = document.createElement('aside')
  document.body.append(host)
  widgetState.attachHost(host)
  const observer = new MutationObserver(() => {})
  const options: MutationObserverInit = { childList: true }
  observer.observe(document.body, options)
  const checkpoint = document.createElement('section')
  checkpoint.setAttribute('data-nook-manual-checkpoint', '')
  document.body.append(checkpoint)

  lifecycle.handleMutations(observer.takeRecords())
  observer.disconnect()

  expect(widgetState.host.kind).toBe(WidgetHostKind.Detached)
  expect(host.isConnected).toBe(false)
  expect(schedule).toHaveBeenCalledOnce()
})

enum ClassificationDelivery {
  Immediate = 'immediate',
  Held = 'held',
}
type TransitionFixtureContext = { readonly self: FocusedFormTransitionFixture }

class FocusedFormTransitionFixture {
  readonly form = document.createElement('form')
  readonly username = document.createElement('input')
  readonly password = document.createElement('input')
  readonly submitter = document.createElement('button')
  readonly submit = vi.fn<() => void>()
  readonly scheduled = vi.fn<() => void>()
  readonly started = Effect.runSync(Deferred.make<void>())
  readonly released = Effect.runSync(Deferred.make<void>())
  readonly recognitions: FocusedCredentialOpportunity[] = []
  delivery = ClassificationDelivery.Immediate
  readonly lifecycle = new AutofillController(lifecycleRequest)
  private readonly generatorContext: TransitionFixtureContext = { self: this }

  constructor() {
    widgetState.dismissed = false
    widgetState.busy = false
    widgetState.credentialActuation = WidgetCredentialActuation.Idle
    this.form.setAttribute('id', 'login-form')
    this.form.setAttribute('class', 'account-panel')
    this.form.setAttribute('method', 'post')
    this.form.setAttribute('action', '/Account/Login')
    this.form.autocomplete = 'off'
    const identity = document.createElement('input')
    identity.type = 'hidden'
    identity.name = 'id'
    const className = document.createElement('input')
    className.type = 'hidden'
    className.name = 'className'
    this.username.id = 'username'
    this.username.name = 'UserName'
    this.password.id = 'password'
    this.password.name = 'Password'
    this.password.type = 'password'
    this.submitter.type = 'submit'
    this.submitter.textContent = 'Log In'
    this.form.append(
      identity,
      className,
      this.username,
      this.password,
      this.submitter,
    )
    this.form.addEventListener('submit', this.submit)
    this.form.addEventListener(
      'focusin',
      focusedCredentialTargetSensor.observe.bind(focusedCredentialTargetSensor),
    )
    document.body.append(this.form)
    vi.spyOn(autofillActivity, 'focusedTargetChanged').mockImplementation(
      this.scheduled,
    )
    vi.spyOn(
      authenticatorEnrollmentInteraction,
      'enrollmentScanBlocked',
    ).mockReturnValue(false)
    vi.spyOn(
      passwordFieldDiscovery,
      'prepareCompanionClassification',
    ).mockImplementation(() => Effect.runPromise(Effect.void))
    vi.spyOn(
      passwordFormInteraction,
      'prepareCompanionWorkflowPolicies',
    ).mockImplementation(() => Effect.runPromise(Effect.void))
    vi.spyOn(
      recoveryCopyObservation,
      'prepareAuthenticationRecoveryEvidence',
    ).mockImplementation(() => Effect.runPromise(Effect.void))
    const setup: Awaited<
      ReturnType<
        typeof pageQrCapture.prepareAuthenticationAuthenticatorSetupObservation
      >
    > = { metadataKey: 'fixture', observation: 'absent' }
    vi.spyOn(
      pageQrCapture,
      'prepareAuthenticationAuthenticatorSetupObservation',
    ).mockImplementation(() => Effect.runPromise(Effect.succeed(setup)))
    vi.spyOn(
      pageQrCapture,
      'authenticationAuthenticatorSetupSnapshotIsCurrent',
    ).mockReturnValue(true)
    const offer: Awaited<
      ReturnType<typeof loginSaveInteraction.loadPendingSaveOffer>
    > = { kind: PendingSaveOfferLoadKind.Absent }
    vi.spyOn(loginSaveInteraction, 'loadPendingSaveOffer').mockImplementation(
      () => Effect.runPromise(Effect.succeed(offer)),
    )
    const connection: Awaited<
      ReturnType<typeof workflowUi.loadPilotVaultConnection>
    > = { kind: PilotVaultConnectionKind.Connected }
    vi.spyOn(workflowUi, 'loadPilotVaultConnection').mockImplementation(() =>
      Effect.runPromise(Effect.succeed(connection)),
    )
    vi.spyOn(workflowUi, 'translatedMessage').mockReturnValue(
      'Translated fixture',
    )
    vi.spyOn(workflowUi, 'translatedMessageWithSubstitution').mockReturnValue(
      'Translated fixture',
    )
    vi.spyOn(
      authenticationRuntimeTransport,
      'sendRuntimeMessageWithoutResponse',
    ).mockImplementation(() => {})
    vi.spyOn(
      authenticationRuntimeTransport,
      'sendAuthenticationWorkflowSnapshotRuntimeMessage',
    ).mockImplementation(this.snapshot.bind(this))
    vi.spyOn(
      authenticationRuntimeTransport,
      'sendCompanionWasmRuntimeMessage',
    ).mockImplementation(this.deliver.bind(this))
  }

  private snapshot(
    message: Parameters<
      typeof authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage
    >[0],
  ) {
    const verdict = classify_companion_authentication_workflow_facts(
      message.payload,
    )
    expect(companion_authentication_workflow_match_kind(verdict)).toBe(
      CompanionAuthenticationWorkflowMatchKind.NoMatch,
    )
    const delivery: Awaited<
      ReturnType<
        typeof authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage
      >
    > = {
      kind: RuntimeMessageDeliveryKind.Delivered,
      response: {
        verdict: { kind: AuthenticationWorkflowSnapshotResponseKind.NoMatch },
        loginMatches: {
          kind: 'ready',
          count: 0,
          description: BROWSER_MESSAGE_KEYS.WidgetLoginNoMatchDescription,
        },
        selectedFacts: { state: 'notApplicable' },
        pilotCapability: 'hidden',
        savedLoginCapability: 'unavailable',
        factsBindingToken: false,
        savedLoginActionAvailable: false,
      },
    }
    return Effect.runPromise(Effect.succeed(delivery))
  }

  private recognition(message: CompanionWasmSessionMessage) {
    switch (message.type) {
      case CompanionWasmSessionMessageType.ClassifyFocusedCredentialField:
      case CompanionWasmSessionMessageType.RevalidateFocusedCredentialField:
        return new FocusedFieldRecognitionOperation(message).run()
      case CompanionWasmSessionMessageType.GetAuthenticationActivityProgress:
      case CompanionWasmSessionMessageType.ClassifyLoginSaveOutcome:
      case GoogleLoginContinuationMessageType.Session:
      case CompanionWasmSessionMessageType.ProjectAuthenticationLoginChecklist:
      case CompanionWasmSessionMessageType.ExtractAuthenticationBackupCodeCandidates:
      case CompanionWasmSessionMessageType.ProjectAuthenticationNavigationPath:
      case CompanionWasmSessionMessageType.AuthenticationAuthenticatorSetupObservation:
      case CompanionWasmSessionMessageType.AuthenticationWorkflowPilotPresentationCapability:
      case CompanionWasmSessionMessageType.PasswordWorkflowActivity:
      case CompanionWasmSessionMessageType.BindAuthenticationPageObservationFacts:
      case CompanionWasmSessionMessageType.AuthenticationPageObservationFactsMatchBinding:
      case CompanionWasmSessionMessageType.AuthenticationEnrollmentWorkflowMatch:
      case CompanionWasmSessionMessageType.HasLoginContext:
      case CompanionWasmSessionMessageType.ClassifyPageInputField:
      case CompanionWasmSessionMessageType.ProbeIdleAuthenticationText:
      case CompanionWasmSessionMessageType.ClassifyPageInputs:
      case CompanionWasmSessionMessageType.LooksLikeLoginAdvanceControlLabel:
      case CompanionWasmSessionMessageType.LooksLikeManualCheckpointLabel:
      case CompanionWasmSessionMessageType.LooksLikePasskeyControlLabel:
      case CompanionWasmSessionMessageType.LooksLikeEmailVerificationBody:
      case CompanionWasmSessionMessageType.LooksLikeOneTimeCodeAutoSubmitSignal:
      case CompanionWasmSessionMessageType.AuthenticationRecoveryCopyEvidence:
      case CompanionWasmSessionMessageType.IsNookVaultAppUrl:
      case CompanionWasmSessionMessageType.DecodeAuthenticationWorkflowRuntimeResponse:
      case CompanionWasmSessionMessageType.DecodeContentRuntimeResponse:
      case CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies:
      case CompanionWasmSessionMessageType.RevalidateApprovedAuthenticationWorkflow:
      case CompanionWasmSessionMessageType.ResolveAuthenticatorEnrollmentCandidates:
      case CompanionWasmSessionMessageType.ValidateReviewedAuthenticatorLabels:
      case CompanionWasmSessionMessageType.ClassifyPersonalField:
      case CompanionWasmSessionMessageType.PlanPersonalFill:
      case CompanionWasmSessionMessageType.SitePageNeed:
        throw new Error('Expected the focused native recognition boundary')
    }
  }
  private deliver(message: CompanionWasmSessionMessage) {
    return Effect.runPromise(this.deliveryEffect(message))
  }
  private deliveryEffect = Effect.fn(
    this.generatorContext,
    function* (message: CompanionWasmSessionMessage) {
      const response = this.recognition(message)
      this.recognitions.push(response.focusedOpportunity)
      switch (this.delivery) {
        case ClassificationDelivery.Immediate:
          break
        case ClassificationDelivery.Held:
          this.delivery = ClassificationDelivery.Immediate
          yield* Deferred.succeed(this.started, void 0)
          yield* Deferred.await(this.released)
          break
      }
      const delivery: Awaited<
        ReturnType<
          typeof authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage
        >
      > = { kind: RuntimeMessageDeliveryKind.Delivered, response }
      return delivery
    },
  )

  private mountUsername = Effect.fn(this.generatorContext, function* () {
    this.form.setAttribute('method', 'get')
    this.submitter.remove()
    this.username.focus()
    yield* Effect.tryPromise(() => this.lifecycle.documentReady())
    expect(
      document
        .querySelector('#nook-auth-widget')
        ?.getAttribute('data-nook-credential-mode'),
    ).toBe('focused')
    expect(this.recognitions).toContain(FocusedCredentialOpportunity.Username)
  })

  run = Effect.fn(this.generatorContext, function* () {
    yield* this.mountUsername()
    this.delivery = ClassificationDelivery.Held
    const oldScan = yield* Effect.forkChild(
      Effect.tryPromise(() => this.lifecycle.documentReady()),
    )
    yield* Deferred.await(this.started)
    this.scheduled.mockClear()
    this.password.focus()
    expect(this.scheduled).toHaveBeenCalledOnce()
    expect(focusedCredentialTargetSensor.target).toMatchObject({
      kind: FocusedCredentialTargetKind.Retained,
      input: this.password,
    })
    yield* Deferred.succeed(this.released, void 0)
    yield* Fiber.join(oldScan)
    // Drive the scan already requested by focus; no new focus/click repairs the target.
    yield* Effect.tryPromise(() => this.lifecycle.documentReady())
    expect.soft(focusedCredentialTargetSensor.target).toMatchObject({
      kind: FocusedCredentialTargetKind.Retained,
      input: this.password,
    })
    expect
      .soft(
        document
          .querySelector('#nook-auth-widget')
          ?.getAttribute('data-nook-credential-mode'),
      )
      .toBe('focused')
    expect
      .soft(this.recognitions)
      .toContain(FocusedCredentialOpportunity.CurrentPassword)
    expect(this.username.value).toBe('')
    expect(this.password.value).toBe('')
    expect(this.submit).not.toHaveBeenCalled()
  })
  currentUnavailable = Effect.fn(this.generatorContext, function* () {
    yield* this.mountUsername()
    const unavailable: Awaited<
      ReturnType<
        typeof authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage
      >
    > = {
      kind: RuntimeMessageDeliveryKind.Unavailable,
    }
    vi.mocked(
      authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage,
    ).mockImplementationOnce(() =>
      Effect.runPromise(Effect.succeed(unavailable)),
    )
    yield* Effect.tryPromise(() => this.lifecycle.documentReady())
    expect(focusedCredentialTargetSensor.target.kind).toBe(
      FocusedCredentialTargetKind.Empty,
    )
    expect(document.querySelectorAll('#nook-auth-widget')).toHaveLength(0)
    expect(this.username.value).toBe('')
    expect(this.password.value).toBe('')
    expect(this.submit).not.toHaveBeenCalled()
  })
}

afterEach(() => {
  workflowUi.removeWidget()
  focusedCredentialInteraction.clear()
  document.body.replaceChildren()
  vi.restoreAllMocks()
})

test('preserves password focus when an older eligible username scan finishes after the POST-to-GET transition', () => {
  const fixture = new FocusedFormTransitionFixture()
  return Effect.runPromise(fixture.run())
})

test('clears a mounted focused widget when the current classification transport is unavailable', () => {
  const fixture = new FocusedFormTransitionFixture()
  return Effect.runPromise(fixture.currentUnavailable())
})

test('a current login form gets another discovery pass when QR instructions change during classification', async () => {
  const fixture = new FocusedFormTransitionFixture()
  vi.spyOn(
    pageQrCapture,
    'authenticationAuthenticatorSetupSnapshotIsCurrent',
  ).mockReturnValue(false)
  const schedule = vi
    .spyOn(fixture.lifecycle, 'requestSurface')
    .mockImplementation(() => {})
  await fixture.lifecycle.documentReady()
  expect(schedule).toHaveBeenCalledOnce()
})
