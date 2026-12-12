import { Effect } from 'effect'
import {
  editableField,
  idleDiscoveryChanges,
  IdleAuthenticationFields,
} from './autofill/idle-authentication-fields'
import { IdleAuthenticationEvidence } from './autofill/idle-authentication-evidence'
import { PassiveLoginScan } from './autofill/passive-login-scan'
import {
  authenticationRouteBrowser,
  type AuthenticationSourceMessage,
} from '../../../nook-web-shared/src/extension/authentication-route-history'
import {
  AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS,
  authenticationFactObserverOptions,
  authenticationFactObserver,
  type AuthenticationMutationBatch,
} from '../../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  passkeyControlSelector,
  passwordFieldDiscovery,
} from '../../../nook-web-shared/src/extension/password-form-fields'
import { simpleVaultRuntime } from '../lib/simple-vault-runtime'
import { authenticatorInteraction } from './autofill/authenticator-actions'
import {
  AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER,
  AuthenticationCheckpointObservation,
  authenticationSurfaceObservation,
} from './autofill/authentication-surface-observation'
import {
  AuthenticationControlActivationDisposition,
  authenticationControlActivationDisposition,
  authenticationWidgetOwnsControl,
} from './autofill/authentication-action-lifecycle'
import { loginPasskeyInteraction } from './autofill/login-passkey-actions'
import { loginSaveInteraction } from './autofill/login-save'
import { removeScannedWidget } from './autofill/message-router'
import { sidePanelPageChangeNotice } from './autofill/side-panel-page-authenticator-setup'
import {
  AuthenticationDiagnosticAvailability,
  AuthenticationDiagnosticGate,
  AuthenticationDiagnosticGateOutcome,
  AuthenticationDiagnosticChannel,
  BrowserConsoleAuthenticationDiagnosticSink,
  type AuthenticationDiagnosticObservation,
} from './autofill/authentication-diagnostics'
import {
  SaveOfferDisplayKind,
  SavePageWatchKind,
  AuthenticatorPickerKind,
  LoginPickerKind,
  WidgetHostKind,
  WidgetCredentialActuation,
  WidgetWorkflowRootKind,
  saveOfferState,
  pickerState,
  autofillActivity,
  widgetState,
} from './autofill/state'
import {
  AutofillStartup,
  type AutofillStartupRequest,
} from './autofill/companion-wasm-gate'
import { authenticatorEnrollmentInteraction } from './enrollment-flow'
import { CredentialPresentationController } from './autofill/credential-presentation'
import { SavePresentationController } from './autofill/save-presentation'
import { EnrollmentPresentationController } from './autofill/enrollment-presentation'
import { FocusedFillController } from './autofill/focused-fill'
import { FocusedUiDisposition } from './autofill/focused-credential-interaction'
import {
  PresentationOutcome,
  type PresentationScope,
} from './autofill/presentation'

interface AutofillControllerRequest {
  readonly autofillActivity: typeof autofillActivity
}

enum PresentationTrigger {
  Surface = 'surface',
  PendingSave = 'pending-save',
}

/** Browser event ownership begins only after vault admission. One bounded
 * mutation window serves a surface, and a save notification can run on its own. */
export class AutofillController {
  private readonly save = new SavePresentationController()
  private readonly focused = new FocusedFillController()
  private readonly enrollment = new EnrollmentPresentationController()
  private readonly owners: ConstructorParameters<
    typeof CredentialPresentationController
  >[0] = {
    save: this.save,
    focused: this.focused,
    enrollment: this.enrollment,
  }
  private readonly credentials = new CredentialPresentationController(
    this.owners,
  )
  private lastScan: PassiveLoginScan | false = false
  private readonly checkpoint = new AuthenticationCheckpointObservation(() =>
    this.requestSurface(),
  )
  private readonly fields = new IdleAuthenticationFields(document)
  private readonly idleEvidence = new IdleAuthenticationEvidence(() =>
    this.requestSurface(),
  )
  private timer: number | false = false
  private surfacePending = false
  private presenting: number | false = false
  constructor(private readonly request: AutofillControllerRequest) {}
  begin(): void {
    const request: AutofillStartupRequest = {
      target: document,
      check: () => simpleVaultRuntime.isRuntimeNookVaultAppUrl(location.href),
      capture: loginSaveInteraction.captureSubmissionIntent,
      discard:
        loginSaveInteraction.discardSubmissionCapture.bind(
          loginSaveInteraction,
        ),
      start: this.startDiscovery.bind(this),
    }
    void new AutofillStartup(request).run()
  }

  private startDiscovery(): void {
    // Bind owners only after the Rust vault URL decision admits this page.
    const { autofillActivity } = this.request
    autofillActivity.pendingSaveChanged = this.requestSave.bind(this)
    autofillActivity.confirmationEnded = this.requestSurface.bind(this)
    autofillActivity.focusedTargetChanged = this.requestFocus.bind(this)
    autofillActivity.selectionReleased = this.requestSurface.bind(this)
    autofillActivity.workflowContinued = this.requestSurface.bind(this)
    autofillActivity.withdraw = this.withdraw.bind(this)
    autofillActivity.vaultRefreshed = this.requestSurface.bind(this)
    const focused = editableField(document.activeElement)
    switch (focused) {
      case false:
        break
      default:
        this.focused.retain(focused)
    }
    void this.documentReady()
    loginSaveInteraction.rememberSubmissionPasswordFields()
    loginSaveInteraction.enableSubmissionCapture()
    document.addEventListener(
      'click',
      (event) => {
        this.observeField(event)
        this.handleAuthenticationControlActivation(event)
        switch (this.credentials.displayGate.observeDrawerActivation(event)) {
          case true:
            this.requestSurface()
            return
          case false:
            return
        }
      },
      true,
    )

    document.addEventListener('focusin', this.observeField.bind(this), true)
    const observer = new MutationObserver((mutations) => {
      loginSaveInteraction.rememberSubmissionPasswordMutations(mutations)
      this.handleMutations(mutations)
    })
    const observerOptions: MutationObserverInit = {
      ...authenticationFactObserverOptions,
      attributeFilter: [...AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER],
    }
    observer.observe(document.documentElement, observerOptions)
    authenticationFactObserver.observeAuthenticationSubmitValueAssignments(
      this.submitterChanged.bind(this),
    )
    const handleWindowMessage = (
      event: MessageEvent<AuthenticationSourceMessage>,
    ) => {
      if (authenticationRouteBrowser.isAuthenticationRouteHistoryMessage(event))
        this.routeChanged()
      else if (
        authenticationFactObserver.isAuthenticationSubmitValueMessage(event)
      )
        this.submitterChanged()
    }
    window.addEventListener('message', handleWindowMessage)
    window.addEventListener('pageshow', (event) => {
      switch (event.persisted) {
        case true:
          loginSaveInteraction.pendingSaveStaged()
          return
        case false:
          return
      }
    })
  }

  observeField(event: Event): void {
    const field = editableField(event.target)
    if (
      !field ||
      widgetState.dismissed ||
      authenticatorEnrollmentInteraction.enrollmentScanBlocked()
    )
      return
    this.focused.retain(field)
    this.requestFocus()
  }

  private requestFocus(): void {
    if (
      this.focused.ready &&
      this.timer === false &&
      !this.requiresWorkflowObservation()
    ) {
      const { autofillActivity } = this.request
      autofillActivity.invalidate()
      void Effect.runPromise(this.focused.present(autofillActivity.sequence))
      return
    }
    this.requestSurface()
  }

  private requiresWorkflowObservation(): boolean {
    return (
      widgetState.host.kind === WidgetHostKind.Attached ||
      this.checkpoint.present ||
      sidePanelPageChangeNotice.hasSetup ||
      widgetState.busy ||
      !widgetState.googleLoginContinuation.idle ||
      widgetState.credentialActuation !== WidgetCredentialActuation.Idle ||
      pickerState.authenticator.kind === AuthenticatorPickerKind.Open ||
      pickerState.login.kind === LoginPickerKind.Open ||
      saveOfferState.display.kind === SaveOfferDisplayKind.Visible ||
      saveOfferState.watch.kind === SavePageWatchKind.Watching ||
      saveOfferState.confirmationActive
    )
  }

  private withdraw(): void {
    if (this.timer !== false) window.clearTimeout(this.timer)
    this.timer = false
    this.surfacePending = false
    this.presenting = false
    this.lastScan = false
    this.idleEvidence.reset()
  }

  routeChanged(): void {
    // An inert history entry cannot change a field or interrupt a workflow.
    // Keep any pending label/media evidence alive for the original owner.
    if (
      this.fields.active ||
      this.requiresWorkflowObservation() ||
      this.presenting
    )
      this.requestSurface()
    else if (loginSaveInteraction.pendingLookupDue) this.requestSave()
  }

  private submitterChanged(): void {
    if (this.fields.active || this.requiresWorkflowObservation())
      this.requestSurface()
  }

  requestSave(): void {
    if (this.presenting) {
      this.requestSurface()
      return
    }
    this.startWindow()
  }

  requestSurface(): void {
    this.request.autofillActivity.invalidate()
    this.idleEvidence.reset()
    this.lastScan = false
    this.queueSurface()
  }

  private queueSurface(): void {
    this.surfacePending = true
    this.startWindow()
  }

  private startWindow(): void {
    if (this.timer !== false) return
    this.timer = window.setTimeout(() => {
      this.timer = false
      const trigger = this.surfacePending
        ? PresentationTrigger.Surface
        : PresentationTrigger.PendingSave
      this.surfacePending = false
      void Effect.runPromise(this.dispatch(trigger))
    }, AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS)
  }

  documentReady(): Promise<void> {
    this.lastScan = false
    return Effect.runPromise(this.dispatch(PresentationTrigger.Surface))
  }

  private readonly context: AutofillControllerContext = { self: this }
  private dispatch = Effect.fn(
    this.context,
    function* (trigger: PresentationTrigger) {
      if (
        widgetState.credentialActuation !== WidgetCredentialActuation.Idle ||
        widgetState.dismissed ||
        saveOfferState.confirmationActive ||
        authenticatorEnrollmentInteraction.enrollmentScanBlocked()
      ) {
        const diagnostic: AuthenticationDiagnosticObservation = {
          gate: AuthenticationDiagnosticGate.Scan,
          outcome: AuthenticationDiagnosticGateOutcome.Skipped,
          candidateCount: 0,
        }
        authenticationDiagnosticChannel.record(diagnostic)
        return
      }
      const { autofillActivity } = this.request
      const sequence = ++autofillActivity.sequence
      const scope: PresentationScope = {
        current: () => sequence === autofillActivity.sequence,
        checkpoint: this.checkpoint,
        revision: this.checkpoint.revision,
        record: (observation) =>
          authenticationDiagnosticChannel.record(observation),
        refresh: () => this.requestSurface(),
      }
      if (this.save.active) {
        yield* this.save.present(scope)
        return
      }
      if (trigger === PresentationTrigger.PendingSave) {
        yield* this.save.pendingOffer(scope)
        return
      }
      this.fields.reconcile()
      this.idleEvidence.reset()
      this.presenting = sequence
      try {
        if (
          this.fields.active ||
          !widgetState.googleLoginContinuation.idle ||
          document.querySelector(passkeyControlSelector)
        ) {
          const diagnostic: AuthenticationDiagnosticObservation = {
            gate: AuthenticationDiagnosticGate.Scan,
            outcome: AuthenticationDiagnosticGateOutcome.Started,
            candidateCount: 0,
          }
          scope.record(diagnostic)
          const passive = new PassiveLoginScan(this.lastScan)
          this.lastScan = passive
          const request: Parameters<typeof this.credentials.present>[0] = {
            scope,
            passive,
          }
          const outcome = yield* this.credentials.present(request)
          if (!scope.current()) return
          switch (outcome) {
            case PresentationOutcome.Inconclusive: {
              const result = yield* this.focused.present(sequence)
              if (scope.current() && result === FocusedUiDisposition.Ready)
                passive.rememberMount()
              return
            }
            case PresentationOutcome.Rendered:
              passive.rememberMount()
              return
            case PresentationOutcome.Removed:
            case PresentationOutcome.Suppressed:
            case PresentationOutcome.Stale:
            case PresentationOutcome.Watching:
              return
          }
        }
        this.lastScan = false
        // A previous document can have submitted a login to this empty page.
        if (loginSaveInteraction.pendingLookupDue) {
          const save = yield* this.save.pendingOffer(scope)
          if (save !== PresentationOutcome.Inconclusive) return
        }
        if (this.enrollment.hasSource) {
          const offer = yield* this.enrollment.standalone(scope)
          if (offer !== PresentationOutcome.Inconclusive) return
        }
        if (scope.current()) {
          this.checkpoint.present = false
          if (widgetState.host.kind === WidgetHostKind.Attached)
            removeScannedWidget()
        }
      } finally {
        if (this.presenting === sequence) this.presenting = false
      }
    },
  )

  handleMutations(records: AuthenticationMutationBatch): void {
    this.checkpoint.revision++
    if (!this.requiresWorkflowObservation()) {
      const changes = idleDiscoveryChanges(records)
      if (!changes.length) return
      if (this.fields.observe(changes)) this.requestSurface()
      else this.idleEvidence.observe(changes)
      return
    }
    // Active workflows now own observation, including while a reply is in flight.
    this.idleEvidence.reset()
    // A modal ancestor can disappear or be moved in a single mutation batch.
    switch (
      widgetState.host.kind === WidgetHostKind.Attached &&
      !widgetState.host.mountedElement.isConnected
    ) {
      case true:
        this.request.autofillActivity.invalidate()
        this.invalidateRenderedAuthenticationAction()
        widgetState.clearRenderedWidget()
        this.requestSurface()
        return
      case false:
        break
    }
    if (this.checkpoint.present && this.checkpoint.changed()) return
    const mountedHost =
      widgetState.host.kind === WidgetHostKind.Attached
        ? widgetState.host.mountedElement
        : false
    const renderedWorkflow =
      widgetState.renderedWorkflowRoot.kind === WidgetWorkflowRootKind.Assigned
        ? widgetState.renderedWorkflowRoot.observation
        : false
    const impactRequest: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records,
      mountedHost,
      renderedWorkflow,
    }
    const impact =
      authenticationSurfaceObservation.authenticationMutationImpact(
        impactRequest,
      )
    if (!impact.shouldScheduleScan) return
    this.request.autofillActivity.invalidate()
    // Immediate checkpoint detection protects a live action. Idle pages can
    // read checkpoint evidence with the next scheduled discovery pass.
    switch (
      (mountedHost !== false ||
        widgetState.busy ||
        pickerState.authenticator.kind === AuthenticatorPickerKind.Open ||
        pickerState.login.kind === LoginPickerKind.Open) &&
      passwordFieldDiscovery.pageHasManualCheckpoint(document)
    ) {
      case true:
        this.invalidateRenderedAuthenticationAction()
        removeScannedWidget()
        this.requestSurface()
        return
      case false:
        break
    }
    // Filling may synchronously schedule a framework update that enables the
    // observed advance control. Keep the mount through that update; the action
    // path still requires a fresh domain decision and exact control identity.
    switch (widgetState.credentialActuation) {
      case WidgetCredentialActuation.WorkflowFill:
      case WidgetCredentialActuation.FocusedSelection:
        this.requestSurface()
        return
      case WidgetCredentialActuation.Idle:
        break
    }
    if (
      widgetState.host.kind === WidgetHostKind.Attached &&
      renderedWorkflow &&
      impact.shouldRemountRenderedWorkflow
    ) {
      this.invalidateRenderedAuthenticationAction()
      removeScannedWidget()
    }
    if (this.lastScan && this.lastScan.allowsMutation(records))
      this.queueSurface()
    else this.requestSurface()
  }

  handleAuthenticationControlActivation(event: Event): void {
    const { target } = event
    const mountedHost =
      widgetState.host.kind === WidgetHostKind.Attached
        ? widgetState.host.mountedElement
        : false
    const renderedWorkflow =
      widgetState.renderedWorkflowRoot.kind === WidgetWorkflowRootKind.Assigned
        ? widgetState.renderedWorkflowRoot.observation
        : false
    if (!renderedWorkflow || !(target instanceof Element)) return
    const control = target.closest(
      'a[href], button, input[type="submit"], input[type="button"], [role="button"]',
    )
    if (!(control instanceof HTMLElement)) return
    const boundary =
      authenticationSurfaceObservation.authenticationWorkflowBoundary(
        renderedWorkflow,
      )
    const ownership: Parameters<typeof authenticationWidgetOwnsControl>[0] = {
      lightTreeContainsControl: Boolean(
        mountedHost && mountedHost.contains(control),
      ),
      shadowTreeContainsControl: Boolean(
        mountedHost && event.composedPath().includes(mountedHost),
      ),
    }
    const dispositionRequest: Parameters<
      typeof authenticationControlActivationDisposition
    >[0] = {
      controlTouchesRenderedWorkflow:
        boundary instanceof Node && boundary.contains(control),
      controlBelongsToMountedWidget: authenticationWidgetOwnsControl(ownership),
      credentialActuation: widgetState.credentialActuation,
    }
    if (
      authenticationControlActivationDisposition(dispositionRequest) !==
      AuthenticationControlActivationDisposition.Invalidate
    ) {
      return
    }
    this.invalidateRenderedAuthenticationAction()
    this.request.autofillActivity.invalidate()
    removeScannedWidget()
    this.requestSurface()
  }

  private invalidateRenderedAuthenticationAction(): void {
    widgetState.busy = false
    authenticatorInteraction.cancelPendingAuthenticatorPickerRequest()
    loginPasskeyInteraction.cancelPendingLoginPickerRequest()
  }
}

const authenticationDiagnosticChannelRequest: ConstructorParameters<
  typeof AuthenticationDiagnosticChannel
>[0] = {
  availability: __NOOK_EXTENSION_DIAGNOSTICS_ENABLED__
    ? AuthenticationDiagnosticAvailability.Enabled
    : AuthenticationDiagnosticAvailability.Disabled,
  sink: new BrowserConsoleAuthenticationDiagnosticSink(),
}
const authenticationDiagnosticChannel = new AuthenticationDiagnosticChannel(
  authenticationDiagnosticChannelRequest,
)
if (__NOOK_EXTENSION_DIAGNOSTICS_ENABLED__) {
  passwordFieldDiscovery.setWorkflowScopeDiagnosticSink(
    authenticationDiagnosticChannel,
  )
  passwordFieldDiscovery.setFieldCandidateDiagnosticSink(
    authenticationDiagnosticChannel,
  )
  passwordFieldDiscovery.setSelectorEntryDiagnosticSink(
    authenticationDiagnosticChannel,
  )
}

const controllerRequest: AutofillControllerRequest = { autofillActivity }
new AutofillController(controllerRequest).begin()

interface AutofillControllerContext {
  readonly self: AutofillController
}
