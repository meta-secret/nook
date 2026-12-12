import { beforeEach, describe, expect, test, vi } from 'vitest'
import { Effect } from 'effect'
import {
  AuthenticationWorkflowAction,
  AuthenticationWorkflowActivity,
  classify_authentication_authenticator_setup_batch,
  type AuthenticationAuthenticatorSetupBatch,
  AuthenticatorCodeResponseKind,
  GeneratedPasswordResponseKind,
  WebsiteLoginOptionsKind,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { BROWSER_MESSAGE_KEYS } from '../../../../nook-web-extension/src/lib/browser-message-keys'
import { PasswordFormScopeKind } from '../../../../nook-web-shared/src/extension/password-form-fields'
import { RevalidatedAuthenticationActionOutcomeKind } from '../../../../nook-web-extension/src/content/autofill/workflow-revalidation'
import type { AuthenticationWorkflowApproval } from '../../../../nook-web-extension/src/lib/auth-workflow-messages'
import {
  FormSubmissionResult,
  type PasswordFormObservation,
} from '../../../../nook-web-shared/src/extension/password-forms'
import { emptyPasswordFormSummary } from '../../../../nook-web-shared/src/extension/password-form-summary-state'

type RevalidationRequest = ConstructorParameters<
  typeof import('../../../../nook-web-extension/src/content/autofill/workflow-revalidation').RevalidatedAuthenticationAction
>[0]
type RevalidationOutcome = Awaited<
  ReturnType<
    typeof import('../../../../nook-web-extension/src/content/autofill/workflow-revalidation').RevalidatedAuthenticationAction.prototype.execute
  >
>

const actionMocks = vi.hoisted(() => ({
  activity: vi.fn(() => ({ currentStep: 1, totalSteps: 3 })),
  progress: vi.fn(),
  clearLoginCredentials: vi.fn(),
  fillLoginCredentials: vi.fn(() => true),
  fillGeneratedPassword: vi.fn(() => true),
  fillOneTimeCode: vi.fn(() => true),
  findWorkflowPasskeyControl: vi.fn(),
  performRevalidation: vi.fn(
    async (request: RevalidationRequest): Promise<RevalidationOutcome> => {
      void request
      const rejectedOutcome: RevalidationOutcome = {
        kind: RevalidatedAuthenticationActionOutcomeKind.Rejected,
      }
      return rejectedOutcome
    },
  ),
  sendAuthenticatorCode: vi.fn(),
  sendLoginFill: vi.fn(),
  sendLoginOptions: vi.fn(),
  openLoginPicker: vi.fn(),
  sendGeneratePassword: vi.fn(),
  submitLoginForm: vi.fn(() => 'submitted'),
  scheduleScan: vi.fn(),
}))

vi.mock('../../../../nook-web-shared/src/extension/password-forms', () => ({
  FormSubmissionResult: {
    NotObserved: 'not-observed',
    Submitted: 'submitted',
    Rejected: 'rejected',
  },
  PasskeyControlLookupKind: { Absent: 'absent', Found: 'found' },
  PasswordFormQueryKind: { Scoped: 'scoped' },
  passwordFormCredentialInteraction: {
    clearLoginCredentials: actionMocks.clearLoginCredentials,
    fillGeneratedPassword: actionMocks.fillGeneratedPassword,
    fillOneTimeCode: actionMocks.fillOneTimeCode,
  },
  passwordFormInteraction: {
    fillLoginCredentials: actionMocks.fillLoginCredentials,
    findWorkflowPasskeyControl: actionMocks.findWorkflowPasskeyControl,
    prepareCompanionWorkflowPolicies: vi.fn(() => Promise.resolve()),
    submitLoginForm: actionMocks.submitLoginForm,
  },
}))

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/authentication-activity-progress',
  async (importOriginal) => {
    const activity = await Effect.runPromise(
      Effect.tryPromise(() =>
        importOriginal<
          typeof import('../../../../nook-web-extension/src/content/autofill/authentication-activity-progress')
        >(),
      ),
    )
    return {
      authenticationActivityProgress: activity.authenticationActivityProgress,
      authentication_workflow_activity_progress: actionMocks.activity,
    }
  },
)

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/workflow-revalidation',
  () => ({
    AuthenticationObservationBindingKind: {
      Unbound: 'unbound',
      Required: 'required',
    },
    RevalidatedAuthenticationActionOutcomeKind: {
      Acted: 'acted',
      Rejected: 'rejected',
      ActionFailed: 'action-failed',
      ControlMissing: 'control-missing',
    },
    RevalidatedAuthenticationActResultKind: {
      Acted: 'acted',
      Failed: 'failed',
      ControlMissing: 'control-missing',
    },
    RevalidatedAuthenticationAction: class {
      constructor(private readonly request: RevalidationRequest) {}
      execute() {
        return actionMocks.performRevalidation(this.request)
      }
      static requiredAuthenticationObservationBinding() {
        return { kind: 'required', token: 'rendered-observation' }
      }
    },
  }),
)

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/login-fill-runtime-adapter',
  () => ({
    LoginFillDeliveryKind: {
      Delivered: 'delivered',
      Unavailable: 'unavailable',
    },
    loginFillRuntimeTransport: {
      sendLoginFillMessage: actionMocks.sendLoginFill,
    },
  }),
)

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter',
  () => ({
    RuntimeMessageDeliveryKind: {
      Delivered: 'delivered',
      Unavailable: 'unavailable',
    },
    authenticationRuntimeTransport: {
      sendCompanionWasmRuntimeMessage: vi.fn(() =>
        Promise.resolve({
          kind: 'delivered',
          response: {
            kind: 2,
            generationProgress: { currentStep: 2, totalSteps: 3 },
          },
        }),
      ),
      sendAuthenticationWorkflowSnapshotRuntimeMessage: vi.fn(),
      sendAuthenticationOutcomeRuntimeMessage: vi.fn(),
      sendAuthenticatorBackupAttachRuntimeMessage: vi.fn(),
      sendAuthenticatorCodeRuntimeMessage: actionMocks.sendAuthenticatorCode,
      sendAuthenticatorEnrollmentConfirmRuntimeMessage: vi.fn(),
      sendAuthenticatorEnrollmentStageRuntimeMessage: vi.fn(),
      sendAuthenticatorOptionsRuntimeMessage: vi.fn(),
      sendAuthenticatorPickerOpenRuntimeMessage: vi.fn(),
      sendAuthenticatorPreviewRuntimeMessage: vi.fn(),
      sendDecodedRuntimeMessage: vi.fn(),
      sendGeneratePasswordRuntimeMessage: actionMocks.sendGeneratePassword,
      sendLoginOptionsRuntimeMessage: actionMocks.sendLoginOptions,
      sendLoginPickerOpenRuntimeMessage: actionMocks.openLoginPicker,
      sendLoginSaveActionRuntimeMessage: vi.fn(),
      sendLoginSaveOfferRuntimeMessage: vi.fn(),
      sendLoginSavePendingRuntimeMessage: vi.fn(),
      sendRuntimeMessageWithoutResponse: vi.fn(),
    },
  }),
)

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/workflow-ui',
  async (importOriginal) => ({
    ...(await importOriginal<
      typeof import('../../../../nook-web-extension/src/content/autofill/workflow-ui')
    >()),
    workflowUi: {
      setFlightProgress: actionMocks.progress,
      translatedMessage: (key: string) => key,
    },
  }),
)

vi.mock(
  '../../../../nook-web-extension/src/content/autofill/state',
  async (importOriginal) => {
    const state =
      await importOriginal<
        typeof import('../../../../nook-web-extension/src/content/autofill/state')
      >()
    return {
      LoginChecklistMountKind: state.LoginChecklistMountKind,
      WidgetCredentialActuation: state.WidgetCredentialActuation,
      WidgetSelectionAdmission: state.WidgetSelectionAdmission,
      AuthenticatorPickerKind: { Closed: 'closed', Open: 'open' },
      LoginPickerKind: { Closed: 'closed', Open: 'open' },
      WidgetControlDisposition: {
        Active: 'active',
        Dismissed: 'dismissed',
        Detached: 'detached',
      },
      WidgetWorkflowAdmissionKind: {
        Unassigned: 'unassigned',
        Assigned: 'assigned',
      },
      PendingPickerTakeKind: {
        Closed: 'closed',
        DifferentRequest: 'different-request',
        Taken: 'taken',
      },
      pickerState: state.pickerState,
      saveOfferState: {
        clearActiveOffer: vi.fn(),
        confirmationActive: false,
      },
      widgetState: state.widgetState,
      autofillActivity: { workflowContinued: actionMocks.scheduleScan },
    }
  },
)
import {
  widgetState,
  WidgetCredentialActuation,
  WidgetSelectionAdmission,
} from '../../../../nook-web-extension/src/content/autofill/state'
import { companionWasmReadiness } from '../../../../nook-web-extension/src/content/autofill/companion-wasm-readiness'
import { authenticationActivityProgress } from '../../../../nook-web-extension/src/content/autofill/authentication-activity-progress'
import { authenticatorInteraction } from '../../../../nook-web-extension/src/content/autofill/authenticator-actions'
import { loginPasskeyInteraction } from '../../../../nook-web-extension/src/content/autofill/login-passkey-actions'
import {
  LoginFillDeliveryKind,
  type LoginFillDelivery,
} from '../../../../nook-web-extension/src/content/autofill/login-fill-runtime-adapter'

const workflow: PasswordFormObservation = {
  root: document,
  formScope: { kind: PasswordFormScopeKind.Unowned },
  summary: { ...emptyPasswordFormSummary, newPasswordFieldCount: 1 },
}

const approvalFacts: AuthenticationWorkflowApproval['facts'] = {
  fields: {
    usernameFieldCount: 1,
    currentPasswordFieldCount: 1,
    newPasswordFieldCount: 0,
    genericPasswordFieldCount: 0,
    oneTimeCodeFieldCount: 0,
    actionablePasswordFieldCount: 1,
    readonlyPasswordFieldCount: 0,
  },
  ceremony: {
    oneTimeCodeProgression: 'advance-control-required',
    manualCheckpoint: 'absent',
    advanceControl: 'present',
  },
  authenticator: {
    authenticatorSetup: 'absent',
    backupCodesCopy: '',
    passkeyControl: 'absent',
    passkeyAccountAvailability: 'unavailable',
    matchingPasskeyAccountCount: 0,
  },
  credentialSubmission: { kind: 'absent' },
}

const approval: AuthenticationWorkflowApproval = {
  workflowKey: 'login:credentials',
  facts: approvalFacts,
}

function revalidationOutcomeKind(kind: string): RevalidationOutcome['kind'] {
  return kind === 'acted'
    ? RevalidatedAuthenticationActionOutcomeKind.Acted
    : kind === 'control-missing'
      ? RevalidatedAuthenticationActionOutcomeKind.ControlMissing
      : RevalidatedAuthenticationActionOutcomeKind.ActionFailed
}

function controls() {
  const result = {
    step: document.createElement('p'),
    title: document.createElement('h2'),
    description: document.createElement('p'),
    continueButton: document.createElement('button'),
  }
  document.body.append(result.continueButton)
  return result
}

enum DeferredResolverKind {
  Waiting = 'waiting',
  Available = 'available',
}

type DeferredResolver<Value> =
  | { kind: DeferredResolverKind.Waiting }
  | {
      kind: DeferredResolverKind.Available
      resolve: (value: Value) => void
    }

function deferred<Value>() {
  let resolver: DeferredResolver<Value> = {
    kind: DeferredResolverKind.Waiting,
  }
  const promise = new Promise<Value>((resolve) => {
    resolver = { kind: DeferredResolverKind.Available, resolve }
  })
  return {
    promise,
    resolve: (value: Value) => {
      if (resolver.kind !== DeferredResolverKind.Available) {
        throw new Error('deferred resolver was not initialized')
      }
      resolver.resolve(value)
    },
  }
}

const emptySetupMetadata: AuthenticationAuthenticatorSetupBatch = {
  visibleInstructionCopies: [],
  qrMedia: 'absent',
}
const authenticatorSetupSnapshot = {
  metadataKey: JSON.stringify(emptySetupMetadata),
  observation:
    classify_authentication_authenticator_setup_batch(emptySetupMetadata),
}
beforeEach(() => {
  document.body.replaceChildren()
  vi.clearAllMocks()
  actionMocks.scheduleScan.mockReset()
  widgetState.dismissed = false
  widgetState.credentialActuation = WidgetCredentialActuation.Idle
  actionMocks.performRevalidation.mockImplementation(async (request) => {
    const actResult = request.act({
      authenticatorSetupSnapshot,
      currentWorkflow: workflow,
      observationBindingToken: 'approved-observation',
      approvedFacts: approvalFacts,
      revalidateCurrentWorkflow: () => workflow,
    })
    return {
      kind: revalidationOutcomeKind(actResult.kind),
    }
  })
})

class UnavailableLoginRevealFixture {
  async verify(): Promise<void> {
    const unavailable: LoginFillDelivery = {
      kind: LoginFillDeliveryKind.Unavailable,
    }
    actionMocks.sendLoginFill.mockResolvedValueOnce(unavailable)
    const request: Parameters<
      typeof loginPasskeyInteraction.fillAndSubmitAccount
    >[0] = {
      account: {
        vaultStoreId: 'vault',
        secretId: 'login',
        authorizationGeneration: 'epoch-1',
      },
      workflow,
      approval,
      ...controls(),
    }
    const outcome = await loginPasskeyInteraction.fillAndSubmitAccount(request)
    expect(outcome).toBe(false)
    expect(actionMocks.scheduleScan).not.toHaveBeenCalled()
    expect(actionMocks.fillLoginCredentials).not.toHaveBeenCalled()
    expect(actionMocks.submitLoginForm).not.toHaveBeenCalled()
    expect(widgetState.credentialActuation).toBe(WidgetCredentialActuation.Idle)
  }
}
const unavailableLoginRevealFixture = new UnavailableLoginRevealFixture()

describe('revalidated authentication actions', () => {
  test(
    'does not schedule a credential-stage scan or submit when reveal is unavailable',
    unavailableLoginRevealFixture.verify.bind(unavailableLoginRevealFixture),
  )
  test('a failed local matcher never publishes a multi-account login picker', async () => {
    vi.spyOn(authenticationActivityProgress, 'prepare').mockReturnValueOnce(
      true,
    )
    const startup = vi
      .spyOn(companionWasmReadiness, 'wait')
      .mockRejectedValueOnce(new Error('Matcher unavailable'))
    actionMocks.sendLoginOptions.mockResolvedValueOnce({
      kind: 'delivered',
      response: {
        kind: WebsiteLoginOptionsKind.Ready,
        authorizationGeneration: 'epoch-1',
        accounts: [{ secretId: 'one' }, { secretId: 'two' }],
      },
    })
    const request = { workflow, approval, ...controls() }
    await loginPasskeyInteraction.continueWithNook(request)
    expect(startup).toHaveBeenCalledOnce()
    expect(actionMocks.activity).toHaveBeenLastCalledWith(
      AuthenticationWorkflowActivity.ReadyLogin,
    )
    expect(actionMocks.progress).toHaveBeenLastCalledWith(
      expect.objectContaining({
        titleKey: BROWSER_MESSAGE_KEYS.WidgetLoginTitle,
      }),
    )
    expect(request.description.textContent).toBe(
      BROWSER_MESSAGE_KEYS.WidgetFillFailed,
    )
    expect(actionMocks.openLoginPicker).not.toHaveBeenCalled()
    expect(actionMocks.sendLoginFill).not.toHaveBeenCalled()
    expect(widgetState.busy).toBe(false)
    expect(request.continueButton.disabled).toBe(false)
  })

  test('failed login preparation retains idle scan ownership and available admission without filling', () =>
    Effect.runPromise(
      Effect.gen(function* () {
        const ui = controls()
        const username: HTMLInputElement = document.createElement('input')
        username.value = 'unchanged-username'
        document.body.append(username)
        vi.spyOn(authenticationActivityProgress, 'prepare').mockReturnValueOnce(
          false,
        )
        const request: Parameters<
          typeof loginPasskeyInteraction.continueWithNook
        >[0] = { workflow, approval, ...ui }
        yield* Effect.tryPromise(
          loginPasskeyInteraction.continueWithNook.bind(
            loginPasskeyInteraction,
            request,
          ),
        )
        expect(widgetState.credentialActuation).toBe(
          WidgetCredentialActuation.Idle,
        )
        expect(widgetState.selectionAdmission()).toBe(
          WidgetSelectionAdmission.Available,
        )
        expect(username.value).toBe('unchanged-username')
        expect(ui.continueButton.disabled).toBe(false)
        expect(actionMocks.fillLoginCredentials).not.toHaveBeenCalled()
        expect(actionMocks.sendLoginFill).not.toHaveBeenCalled()
        expect(actionMocks.submitLoginForm).not.toHaveBeenCalled()
      }),
    ))
  test('revalidates the post-fill submission through a fresh domain decision', async () => {
    const ui = controls()
    ui.continueButton.disabled = true
    let browserReactionSettled = false
    actionMocks.fillLoginCredentials.mockImplementationOnce(() => {
      queueMicrotask(() => {
        expect(widgetState.credentialActuation).toBe(
          WidgetCredentialActuation.WorkflowFill,
        )
        ui.continueButton.disabled = false
        browserReactionSettled = true
      })
      return true
    })
    actionMocks.performRevalidation.mockImplementation(async (request) => {
      if (actionMocks.performRevalidation.mock.calls.length === 3) {
        expect(browserReactionSettled).toBe(true)
        expect(ui.continueButton.disabled).toBe(false)
      }
      const actResult = request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      return {
        kind: revalidationOutcomeKind(actResult.kind),
      }
    })
    actionMocks.sendLoginFill.mockResolvedValue({
      kind: 'delivered',
      response: { ok: true, username: 'person', password: 'secret' },
    })
    const password = document.createElement('input')
    password.type = 'password'
    actionMocks.submitLoginForm.mockImplementationOnce(() => {
      document.body.append(password)
      return FormSubmissionResult.Submitted
    })
    actionMocks.scheduleScan.mockImplementationOnce(() => {
      expect(widgetState.credentialActuation).toBe(
        WidgetCredentialActuation.Idle,
      )
      expect(password.isConnected).toBe(true)
    })

    await expect(
      loginPasskeyInteraction.fillAndSubmitAccount({
        account: {
          vaultStoreId: 'vault',
          secretId: 'login',
          authorizationGeneration: 'epoch-1',
        },
        workflow,
        approval,
        ...ui,
      }),
    ).resolves.toBe(true)

    expect(actionMocks.performRevalidation).toHaveBeenCalledTimes(3)
    expect(actionMocks.performRevalidation.mock.calls[1]?.[0]).toMatchObject({
      observationBinding: {
        kind: 'required',
        token: 'approved-observation',
      },
    })
    expect(actionMocks.performRevalidation.mock.calls[2]?.[0]).toMatchObject({
      expectedAction: AuthenticationWorkflowAction.ContinueWithNook,
      observationBinding: { kind: 'unbound' },
    })
    expect(actionMocks.fillLoginCredentials).toHaveBeenCalledOnce()
    expect(actionMocks.submitLoginForm).toHaveBeenCalledOnce()
    expect(widgetState.credentialActuation).toBe(WidgetCredentialActuation.Idle)
    expect(actionMocks.scheduleScan).toHaveBeenCalledOnce()
  })

  test('authorizes OTP release before filling the returned code', async () => {
    actionMocks.sendAuthenticatorCode.mockResolvedValue({
      kind: 'delivered',
      response: {
        kind: AuthenticatorCodeResponseKind.Ready,
        code: '123456',
        expiresAt: Date.now() + 30_000,
      },
    })

    await expect(
      authenticatorInteraction.fillAuthenticatorCode({
        account: { vaultStoreId: 'vault', secretId: 'otp' },
        workflow,
        approval,
        ...controls(),
      }),
    ).resolves.toBe(true)

    expect(actionMocks.performRevalidation).toHaveBeenCalledTimes(2)
    expect(actionMocks.sendAuthenticatorCode).toHaveBeenCalledOnce()
    expect(actionMocks.fillOneTimeCode).toHaveBeenCalledOnce()
  })

  test('scrubs delayed login credentials after the approved surface is replaced', async () => {
    const response = { ok: true, username: 'person', password: 'secret' }
    const delivery = deferred<{ kind: string; response: typeof response }>()
    actionMocks.sendLoginFill.mockReturnValue(delivery.promise)
    const ui = controls()
    const pending = loginPasskeyInteraction.fillAndSubmitAccount({
      account: {
        vaultStoreId: 'vault',
        secretId: 'login',
        authorizationGeneration: 'epoch-1',
      },
      workflow,
      approval,
      ...ui,
    })
    await vi.waitFor(() => expect(actionMocks.sendLoginFill).toHaveBeenCalled())
    ui.continueButton.remove()
    delivery.resolve({ kind: 'delivered', response })

    await expect(pending).resolves.toBe(false)
    expect(response.password).toBe('')
    expect(actionMocks.fillLoginCredentials).not.toHaveBeenCalled()
  })

  test('scrubs a delayed authenticator code after the approved surface is replaced', async () => {
    const response = {
      kind: AuthenticatorCodeResponseKind.Ready,
      code: '123456',
      expiresAt: Date.now() + 30_000,
    }
    const delivery = deferred<{ kind: string; response: typeof response }>()
    actionMocks.sendAuthenticatorCode.mockReturnValue(delivery.promise)
    const ui = controls()
    const pending = authenticatorInteraction.fillAuthenticatorCode({
      account: { vaultStoreId: 'vault', secretId: 'otp' },
      workflow,
      approval,
      ...ui,
    })
    await vi.waitFor(() =>
      expect(actionMocks.sendAuthenticatorCode).toHaveBeenCalled(),
    )
    ui.continueButton.remove()
    delivery.resolve({ kind: 'delivered', response })

    await expect(pending).resolves.toBe(false)
    expect(response.code).toBe('')
    expect(actionMocks.fillOneTimeCode).not.toHaveBeenCalled()
  })

  test('scrubs a delayed generated password after the approved surface is replaced', async () => {
    const response = {
      kind: GeneratedPasswordResponseKind.Generated,
      password: 'generated-secret',
    }
    const delivery = deferred<{ kind: string; response: typeof response }>()
    actionMocks.sendGeneratePassword.mockReturnValue(delivery.promise)
    const ui = controls()
    const pending = loginPasskeyInteraction.generatePasswordWithNook({
      workflow,
      approval,
      ...ui,
    })
    await vi.waitFor(() =>
      expect(actionMocks.sendGeneratePassword).toHaveBeenCalled(),
    )
    ui.continueButton.remove()
    delivery.resolve({ kind: 'delivered', response })

    await pending
    expect(response.password).toBe('')
    expect(actionMocks.fillGeneratedPassword).not.toHaveBeenCalled()
  })

  test('actuates only the passkey control returned by approved lookup', async () => {
    const approvedControl = document.createElement('button')
    actionMocks.findWorkflowPasskeyControl.mockReturnValue({
      kind: 'found',
      control: approvedControl,
    })
    const click = vi.spyOn(approvedControl, 'click')
    const ui = controls()
    document.body.append(ui.continueButton)

    await loginPasskeyInteraction.proposePasskeyWithNook({
      description: ui.description,
      continueButton: ui.continueButton,
      action: AuthenticationWorkflowAction.UsePasskey,
      workflow,
      approval,
    })
    expect(click).not.toHaveBeenCalled()

    await loginPasskeyInteraction.proposePasskeyWithNook({
      description: ui.description,
      continueButton: ui.continueButton,
      action: AuthenticationWorkflowAction.UsePasskey,
      workflow,
      approval,
    })

    expect(click).toHaveBeenCalledOnce()
  })

  test('does not prepare passkey actuation after approval is withdrawn', async () => {
    const approvedControl = document.createElement('button')
    actionMocks.findWorkflowPasskeyControl.mockReturnValue({
      kind: 'found',
      control: approvedControl,
    })
    const click = vi.spyOn(approvedControl, 'click')
    const ui = controls()
    actionMocks.performRevalidation.mockImplementationOnce(async (request) => {
      widgetState.dismissed = true
      expect(request.approvalIsActive()).toBe(false)
      return { kind: RevalidatedAuthenticationActionOutcomeKind.Rejected }
    })

    await loginPasskeyInteraction.proposePasskeyWithNook({
      description: ui.description,
      continueButton: ui.continueButton,
      action: AuthenticationWorkflowAction.UsePasskey,
      workflow,
      approval,
    })

    expect(click).not.toHaveBeenCalled()
    expect(actionMocks.findWorkflowPasskeyControl).not.toHaveBeenCalled()
  })

  test('revalidates the submit route after credential input handlers run', async () => {
    const response = {
      ok: true,
      username: 'ada@example.test',
      password: 'vault-secret',
    }
    actionMocks.sendLoginFill.mockResolvedValue({
      kind: 'delivered',
      response,
    })
    actionMocks.performRevalidation.mockImplementationOnce(async (request) => {
      const result = request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      return { kind: revalidationOutcomeKind(result.kind) }
    })
    actionMocks.performRevalidation.mockImplementationOnce(async (request) => {
      const result = request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      return { kind: revalidationOutcomeKind(result.kind) }
    })
    actionMocks.performRevalidation.mockImplementationOnce(async () => ({
      kind: RevalidatedAuthenticationActionOutcomeKind.Rejected,
    }))

    await expect(
      loginPasskeyInteraction.fillAndSubmitAccount({
        account: {
          vaultStoreId: 'vault',
          secretId: 'login',
          authorizationGeneration: 'epoch-1',
        },
        workflow,
        approval,
        ...controls(),
      }),
    ).resolves.toBe(false)

    expect(actionMocks.fillLoginCredentials).toHaveBeenCalledOnce()
    expect(actionMocks.submitLoginForm).not.toHaveBeenCalled()
    expect(actionMocks.clearLoginCredentials).toHaveBeenCalledOnce()
    expect(response.password).toBe('')
    expect(widgetState.credentialActuation).toBe(WidgetCredentialActuation.Idle)
    expect(actionMocks.scheduleScan).toHaveBeenCalledOnce()
  })

  test('clears filled credentials when fill revalidation throws after actuation', async () => {
    const response = {
      ok: true,
      username: 'ada@example.test',
      password: 'vault-secret',
    }
    actionMocks.sendLoginFill.mockResolvedValue({
      kind: 'delivered',
      response,
    })
    actionMocks.performRevalidation.mockImplementationOnce(async (request) => {
      const result = request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      return { kind: revalidationOutcomeKind(result.kind) }
    })
    actionMocks.performRevalidation.mockImplementationOnce(async (request) => {
      request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      throw new Error('fill revalidation failed')
    })

    await expect(
      loginPasskeyInteraction.fillAndSubmitAccount({
        account: {
          vaultStoreId: 'vault',
          secretId: 'login',
          authorizationGeneration: 'epoch-1',
        },
        workflow,
        approval,
        ...controls(),
      }),
    ).rejects.toThrow('fill revalidation failed')

    expect(actionMocks.fillLoginCredentials).toHaveBeenCalledOnce()
    expect(actionMocks.submitLoginForm).not.toHaveBeenCalled()
    expect(actionMocks.clearLoginCredentials).toHaveBeenCalledOnce()
    expect(response.password).toBe('')
    expect(widgetState.credentialActuation).toBe(WidgetCredentialActuation.Idle)
  })

  test('clears filled credentials when post-fill revalidation throws', async () => {
    const response = {
      ok: true,
      username: 'ada@example.test',
      password: 'vault-secret',
    }
    actionMocks.sendLoginFill.mockResolvedValue({
      kind: 'delivered',
      response,
    })
    actionMocks.performRevalidation.mockImplementation(async (request) => {
      if (actionMocks.performRevalidation.mock.calls.length === 3) {
        throw new Error('post-fill revalidation failed')
      }
      const result = request.act({
        authenticatorSetupSnapshot,
        currentWorkflow: workflow,
        observationBindingToken: 'approved-observation',
        approvedFacts: approvalFacts,
        revalidateCurrentWorkflow: () => workflow,
      })
      return { kind: revalidationOutcomeKind(result.kind) }
    })

    await expect(
      loginPasskeyInteraction.fillAndSubmitAccount({
        account: {
          vaultStoreId: 'vault',
          secretId: 'login',
          authorizationGeneration: 'epoch-1',
        },
        workflow,
        approval,
        ...controls(),
      }),
    ).rejects.toThrow('post-fill revalidation failed')

    expect(actionMocks.fillLoginCredentials).toHaveBeenCalledOnce()
    expect(actionMocks.submitLoginForm).not.toHaveBeenCalled()
    expect(actionMocks.clearLoginCredentials).toHaveBeenCalledOnce()
    expect(response.password).toBe('')
    expect(widgetState.credentialActuation).toBe(WidgetCredentialActuation.Idle)
  })

  test('refuses a TOTP that expires during revalidation', async () => {
    const response = {
      kind: AuthenticatorCodeResponseKind.Ready,
      code: '123456',
      expiresAt: Date.now() - 1,
    }
    actionMocks.sendAuthenticatorCode.mockResolvedValue({
      kind: 'delivered',
      response,
    })

    await expect(
      authenticatorInteraction.fillAuthenticatorCode({
        account: { vaultStoreId: 'vault', secretId: 'otp' },
        workflow,
        approval,
        ...controls(),
      }),
    ).resolves.toBe(false)

    expect(actionMocks.fillOneTimeCode).not.toHaveBeenCalled()
    expect(response.code).toBe('')
  })

  test('binds generated password release and fill to one observation', async () => {
    actionMocks.sendGeneratePassword.mockResolvedValue({
      kind: 'delivered',
      response: {
        kind: GeneratedPasswordResponseKind.Generated,
        password: 'generated-secret',
      },
    })

    await loginPasskeyInteraction.generatePasswordWithNook({
      workflow,
      approval,
      ...controls(),
    })

    expect(actionMocks.performRevalidation).toHaveBeenCalledTimes(2)
    expect(actionMocks.performRevalidation.mock.calls[1]?.[0]).toMatchObject({
      expectedAction: AuthenticationWorkflowAction.GeneratePassword,
      observationBinding: {
        kind: 'required',
        token: 'approved-observation',
      },
    })
    expect(actionMocks.fillGeneratedPassword).toHaveBeenCalledWith(
      expect.objectContaining({ password: 'generated-secret' }),
    )
  })
})
