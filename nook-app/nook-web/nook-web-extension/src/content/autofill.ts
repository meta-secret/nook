import { Effect } from 'effect'
import {
  editableField,
  idleDiscoveryChanges,
  IdleAuthenticationFields,
} from './autofill/idle-authentication-fields'
import { IdleAuthenticationEvidence } from './autofill/idle-authentication-evidence'
import { PassiveLoginScan } from './autofill/passive-login-scan'
/* eslint-disable nook-typed-api/no-raw-object-arguments -- DOM observations are converted into typed Rust requests at this content boundary. */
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
  FocusedSurfaceKind,
  FocusedUiDisposition,
  focusedCredentialInteraction,
  focusedCredentialTargetSensor,
} from './autofill/focused-credential-interaction'
import {
  PersonalFillDisposition,
  PersonalFillSurfaceKind,
  personalFillInteraction,
  personalFillTargetSensor,
} from './autofill/personal-fill-interaction'
import { companionWasmReadiness } from './autofill/companion-wasm-readiness'
import { AuthenticationWorkflowSnapshotResponseKind } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { CompanionWasmSessionMessageType } from '../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import { AuthenticationWorkflowClassification } from '../../../nook-web-shared/src/extension/password-form-classified-observations'
import {
  passwordFieldDiscovery,
  passwordFormInteraction,
} from '../../../nook-web-shared/src/extension/password-forms'
import { simpleVaultRuntime } from '../lib/simple-vault-runtime'
import {
  NamecheapWidgetDisplayEligibility,
  NamecheapWidgetDisplayGate,
} from '../lib/auth-widget-policy'
import { AuthenticationObservationPurpose } from '../lib/authentication-observation-purpose'
import { recoveryCopyObservation } from '../lib/backup-code-candidates'
import { pageQrCapture } from '../lib/page-qr-capture'
import {
  AuthenticationWorkflowSnapshotMessageType,
  MAX_AUTHENTICATION_WORKFLOW_TRANSPORT_OBSERVATIONS,
} from '../lib/auth-workflow-messages'
import { authenticatorInteraction } from './autofill/authenticator-actions'
import {
  AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER,
  AUTHENTICATION_VIEWPORT_EVENTS,
  AuthenticationCheckpointObservation,
  authenticationSurfaceObservation,
} from './autofill/authentication-surface-observation'
import {
  AuthenticationControlActivationDisposition,
  authenticationControlActivationDisposition,
  authenticationWidgetOwnsControl,
} from './autofill/authentication-action-lifecycle'
import {
  RuntimeMessageDeliveryKind,
  loginPasskeyInteraction,
  authenticationRuntimeTransport,
} from './autofill/login-passkey-actions'
import {
  PendingSaveOfferLoadKind,
  loginSaveInteraction,
} from './autofill/login-save'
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
  ScanScheduleKind,
  AuthenticationScanValidity,
  AuthenticatorPickerKind,
  LoginPickerKind,
  WidgetHostKind,
  WidgetCredentialActuation,
  WidgetWorkflowKeyKind,
  WidgetWorkflowRootKind,
  saveOfferState,
  pickerState,
  scanState,
  widgetState,
} from './autofill/state'
import { runAfterCompanionWasmReady } from './autofill/companion-wasm-gate'
import {
  WidgetVaultPresentationProjection,
  WidgetVaultPresentationKind,
} from './autofill/widget-presentation-state'
import { authenticationWidgetRenderer } from './autofill/widget-rendering'
import { authenticationWidgetPosition } from './autofill/widget-position'
import { workflowUi } from './autofill/workflow-ui'
import { authenticatorEnrollmentInteraction } from './enrollment-flow'

enum AuthenticationScanOutcome {
  Inconclusive = 'inconclusive',
  Removed = 'removed',
  Rendered = 'rendered',
  Stale = 'stale',
  Suppressed = 'suppressed',
  Watching = 'watching',
}

type AuthenticationScanRenderLifecycleRequest = {
  readonly scanState: typeof scanState
}

export class AuthenticationScanRenderLifecycle {
  constructor(
    private readonly request: AuthenticationScanRenderLifecycleRequest,
  ) {}

  private recordDiagnostic(
    observation: AuthenticationDiagnosticObservation,
  ): void {
    authenticationDiagnosticChannel.record(observation)
  }

  private removeInconclusiveWidget(): void {
    if (
      focusedCredentialInteraction.hasSurface === FocusedSurfaceKind.Empty &&
      personalFillInteraction.hasSurface === PersonalFillSurfaceKind.Empty
    )
      removeScannedWidget()
  }

  private lastScan: PassiveLoginScan | false = false
  private focusedDiscoverySequence = -1
  private readonly checkpoint = new AuthenticationCheckpointObservation(() =>
    this.invalidateAndSchedule(),
  )
  private readonly fields = new IdleAuthenticationFields(document)
  private readonly idleEvidence = new IdleAuthenticationEvidence(() =>
    this.invalidateAndSchedule(),
  )

  private invalidateAndSchedule(): void {
    this.idleEvidence.discardLabelReferences()
    this.request.scanState.invalidatePendingScan()
    this.schedule()
  }

  private async renderFocusedField(
    sequence: number,
  ): Promise<FocusedUiDisposition> {
    const rendered = await focusedCredentialInteraction.tryRender()
    if (
      rendered === FocusedUiDisposition.Unavailable &&
      sequence === this.request.scanState.sequence
    ) {
      const personal = await personalFillInteraction.tryRender()
      if (
        personal === PersonalFillDisposition.Unavailable &&
        sequence === this.request.scanState.sequence
      )
        removeScannedWidget()
    }
    return rendered
  }

  observeField(event: Event): void {
    const field = editableField(event.target)
    if (
      !field ||
      widgetState.dismissed ||
      authenticatorEnrollmentInteraction.enrollmentScanBlocked()
    )
      return
    focusedCredentialTargetSensor.retain(field)
    personalFillTargetSensor.retain(field)
    const state = this.request.scanState
    if (
      this.focusedDiscoverySequence === state.sequence &&
      state.scheduleState.kind === ScanScheduleKind.Idle &&
      !this.requiresWorkflowObservation()
    ) {
      state.invalidatePendingScan()
      this.focusedDiscoverySequence = state.sequence
      void this.renderFocusedField(state.sequence)
      return
    }
    state.invalidatePendingScan()
    this.schedule()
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

  private async performScanAndRender(
    passive: PassiveLoginScan,
  ): Promise<AuthenticationScanOutcome> {
    switch (widgetState.credentialActuation) {
      case WidgetCredentialActuation.WorkflowFill:
      case WidgetCredentialActuation.FocusedSelection:
        return AuthenticationScanOutcome.Suppressed
      case WidgetCredentialActuation.Idle:
        break
    }
    if (widgetState.dismissed) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Suppressed
    }
    if (saveOfferState.confirmationActive) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Suppressed
    }
    if (authenticatorEnrollmentInteraction.enrollmentScanBlocked()) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Suppressed
    }
    const sequence = ++this.request.scanState.sequence
    const startedDiagnostic: AuthenticationDiagnosticObservation = {
      gate: AuthenticationDiagnosticGate.Scan,
      outcome: AuthenticationDiagnosticGateOutcome.Started,
      candidateCount: 0,
    }
    this.recordDiagnostic(startedDiagnostic)
    if (saveOfferState.display.kind === SaveOfferDisplayKind.Visible) {
      const { offer } = saveOfferState.display
      if (
        widgetState.workflowKey.kind !== WidgetWorkflowKeyKind.Assigned ||
        widgetState.workflowKey.key !== `save:${offer.offerId}`
      ) {
        const rendered = await loginSaveInteraction.renderSaveOfferWidget(offer)
        if (!rendered || sequence !== this.request.scanState.sequence)
          return AuthenticationScanOutcome.Stale
      }
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.WidgetRendering,
        outcome: AuthenticationDiagnosticGateOutcome.Rendered,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Rendered
    }
    if (saveOfferState.watch.kind === SavePageWatchKind.Watching) {
      void loginSaveInteraction.evaluatePendingSaveEvidence()
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Watching
    }
    const revision = this.checkpoint.revision
    const fieldClassification =
      passwordFieldDiscovery.prepareCompanionClassification(document)
    await fieldClassification
    await recoveryCopyObservation.prepareAuthenticationRecoveryEvidence(
      AuthenticationObservationPurpose.PassiveScan,
    )
    const setupSnapshot =
      await pageQrCapture.prepareAuthenticationAuthenticatorSetupObservation(
        AuthenticationObservationPurpose.PassiveScan,
      )
    if (sequence !== this.request.scanState.sequence)
      return AuthenticationScanOutcome.Stale
    if (
      !pageQrCapture.authenticationAuthenticatorSetupSnapshotIsCurrent(
        setupSnapshot,
      )
    ) {
      if (authenticationSurfaceObservation.hasCredentialSurface(document))
        this.schedule()
      return AuthenticationScanOutcome.Stale
    }
    this.checkpoint.observePage()
    sidePanelPageChangeNotice.observe(setupSnapshot.observation)
    const { copy: recoveryCopy, hint: backupCodesHint } =
      recoveryCopyObservation.authenticationRecoveryEvidence()
    const enrollmentHintsRequest: Parameters<
      typeof authenticatorEnrollmentInteraction.detectEnrollmentHintsFromRecoveryCopy
    >[0] = {
      recoveryCopy,
      authenticatorSetupObservation: setupSnapshot.observation,
    }
    const enrollmentHints =
      authenticatorEnrollmentInteraction.detectEnrollmentHintsFromRecoveryCopy(
        enrollmentHintsRequest,
      )
    enrollmentHints.backupCodes = backupCodesHint === 'present'
    const companionPoliciesRequest: Parameters<
      typeof passwordFormInteraction.prepareCompanionWorkflowPolicies
    >[0] = {
      authenticatorSetupHint: enrollmentHints.qr,
      backupCodesHint: enrollmentHints.backupCodes,
    }
    passive.observe(companionPoliciesRequest)
    const canObserveWorkflow = passwordFieldDiscovery.usernameEvidenceAvailable
    if (canObserveWorkflow && !passive.candidate) {
      await passwordFormInteraction.prepareCompanionWorkflowPolicies(
        companionPoliciesRequest,
      )
    }
    const pendingOffer = await loginSaveInteraction.loadPendingSaveOffer()
    if (sequence !== this.request.scanState.sequence)
      return AuthenticationScanOutcome.Stale
    if (pendingOffer.kind === PendingSaveOfferLoadKind.Loaded) {
      loginSaveInteraction.beginPendingSaveWatch(pendingOffer.offer)
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Watching
    }
    if (!canObserveWorkflow) {
      removeScannedWidget()
      return AuthenticationScanOutcome.Removed
    }
    if (passive.candidate) {
      if (
        this.lastScan === passive &&
        pageQrCapture.authenticationAuthenticatorSetupSnapshotIsCurrent(
          setupSnapshot,
        ) &&
        passive.retain()
      )
        return AuthenticationScanOutcome.Suppressed
      await passwordFormInteraction.prepareCompanionWorkflowPolicies(
        companionPoliciesRequest,
      )
      if (sequence !== this.request.scanState.sequence)
        return AuthenticationScanOutcome.Stale
    }
    const workflowForms = passwordFormInteraction
      .summarizeAuthenticationWorkflowForms()
      .slice(0, MAX_AUTHENTICATION_WORKFLOW_TRANSPORT_OBSERVATIONS)
    await widgetState.googleLoginContinuation.observe(workflowForms)
    switch (this.request.scanState.validity(sequence)) {
      case AuthenticationScanValidity.Stale:
        return AuthenticationScanOutcome.Stale
      case AuthenticationScanValidity.Current:
        break
    }
    const workflowFormsDiagnostic: AuthenticationDiagnosticObservation = {
      gate: AuthenticationDiagnosticGate.WorkflowFormDiscovery,
      outcome:
        workflowForms.length === 0
          ? AuthenticationDiagnosticGateOutcome.Empty
          : AuthenticationDiagnosticGateOutcome.CandidatesFound,
      candidateCount: workflowForms.length,
    }
    this.recordDiagnostic(workflowFormsDiagnostic)
    // Setup material starts an enrollment ceremony. Recovery hints remain part
    // of an active OTP challenge so Rust can keep code fill as the primary action,
    // while a direct backup-code-only page still exposes the save ceremony.
    if (
      (enrollmentHints.qr === 'present' || enrollmentHints.backupCodes) &&
      workflowForms.length === 0
    ) {
      const enrollmentMatchDelivery =
        await authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage({
          type: CompanionWasmSessionMessageType.AuthenticationEnrollmentWorkflowMatch,
          payload: {
            // This existing generated enrollment ABI requires a boolean scalar.
            authenticatorSetupHint: enrollmentHints.qr === 'present',
            backupCodesCopy: recoveryCopy,
            manualCheckpointPresent: this.checkpoint.present,
          },
        })
      if (
        enrollmentMatchDelivery.kind ===
          RuntimeMessageDeliveryKind.Unavailable ||
        typeof enrollmentMatchDelivery.response !== 'object' ||
        !('kind' in enrollmentMatchDelivery.response)
      ) {
        removeScannedWidget()
        return AuthenticationScanOutcome.Removed
      }
      const enrollmentMatch = enrollmentMatchDelivery.response
      if (enrollmentMatch.kind !== 'matched') {
        const diagnostic: AuthenticationDiagnosticObservation = {
          gate: AuthenticationDiagnosticGate.RustAdmission,
          outcome: AuthenticationDiagnosticGateOutcome.Rejected,
          candidateCount: 0,
        }
        this.recordDiagnostic(diagnostic)
        removeScannedWidget()
        return AuthenticationScanOutcome.Removed
      }
      if (
        !('pilotCapability' in enrollmentMatch) ||
        enrollmentMatch.pilotCapability !== 'propose-action'
      ) {
        removeScannedWidget()
        return AuthenticationScanOutcome.Removed
      }
      authenticatorInteraction.cancelPendingAuthenticatorPickerRequest()
      loginPasskeyInteraction.cancelPendingLoginPickerRequest()
      const vaultConnection = await workflowUi.loadPilotVaultConnection()
      if (sequence !== this.request.scanState.sequence)
        return AuthenticationScanOutcome.Stale
      const nookTypedArgs0_0: Parameters<
        typeof authenticationWidgetRenderer.renderEnrollmentWidget
      >[0] = {
        authenticatorSetupSnapshot: setupSnapshot,
        hints: enrollmentHints,
        snapshot: enrollmentMatch.snapshot,
        vaultConnection,
      }
      if (
        !(await this.checkpoint.canPublishAfterMutations(revision)) ||
        sequence !== this.request.scanState.sequence
      )
        return AuthenticationScanOutcome.Stale
      authenticationWidgetRenderer.renderEnrollmentWidget(nookTypedArgs0_0)
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.WidgetRendering,
        outcome: AuthenticationDiagnosticGateOutcome.Rendered,
        candidateCount: 0,
      }
      this.recordDiagnostic(diagnostic)
      return AuthenticationScanOutcome.Rendered
    }
    if (workflowForms.length === 0) {
      this.removeInconclusiveWidget()
      return AuthenticationScanOutcome.Inconclusive
    }
    const namecheapDisplayRequest: Parameters<
      typeof namecheapWidgetDisplayGate.eligibility
    >[0] = {
      hostname: location.hostname,
      pathname: location.pathname,
    }
    if (
      namecheapWidgetDisplayGate.eligibility(namecheapDisplayRequest) ===
      NamecheapWidgetDisplayEligibility.AwaitingTrustedActivation
    ) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: workflowForms.length,
      }
      this.recordDiagnostic(diagnostic)
      removeScannedWidget()
      return AuthenticationScanOutcome.Suppressed
    }

    const classifiedRequest: ConstructorParameters<
      typeof AuthenticationWorkflowClassification
    >[0] = {
      workflowForms,
      authenticatorSetupHint: enrollmentHints.qr,
      backupCodesHint: enrollmentHints.backupCodes,
    }
    const classifiedWorkflows = new AuthenticationWorkflowClassification(
      classifiedRequest,
    ).observations
    const classifiedDiagnostic: AuthenticationDiagnosticObservation = {
      gate: AuthenticationDiagnosticGate.WorkflowClassification,
      outcome:
        classifiedWorkflows.length === 0
          ? AuthenticationDiagnosticGateOutcome.Empty
          : AuthenticationDiagnosticGateOutcome.CandidatesFound,
      candidateCount: classifiedWorkflows.length,
    }
    this.recordDiagnostic(classifiedDiagnostic)
    if (classifiedWorkflows.length === 0) {
      this.removeInconclusiveWidget()
      return AuthenticationScanOutcome.Inconclusive
    }
    const message: Parameters<
      typeof authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage
    >[0] = {
      type: AuthenticationWorkflowSnapshotMessageType.NookAuthenticationWorkflowSnapshot,
      payload: {
        origin: location.origin,
        observations: classifiedWorkflows.map(({ facts }) => facts),
      },
    }
    const delivery =
      await authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage(
        message,
      )
    if (sequence !== this.request.scanState.sequence)
      return AuthenticationScanOutcome.Stale
    if (delivery.kind === RuntimeMessageDeliveryKind.Unavailable) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.RuntimeTransport,
        outcome: AuthenticationDiagnosticGateOutcome.Unavailable,
        candidateCount: classifiedWorkflows.length,
      }
      this.recordDiagnostic(diagnostic)
      removeScannedWidget()
      return AuthenticationScanOutcome.Removed
    }
    const { response } = delivery
    const { verdict, loginMatches } = response
    if (
      verdict.kind !== AuthenticationWorkflowSnapshotResponseKind.Matched ||
      !('snapshot' in verdict) ||
      response.selectedFacts.state !== 'selected'
    ) {
      if (
        verdict.kind === AuthenticationWorkflowSnapshotResponseKind.NoMatch &&
        response.selectedFacts.state === 'notApplicable'
      )
        passive.snapshotDelivered()
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.RustAdmission,
        outcome: AuthenticationDiagnosticGateOutcome.Rejected,
        candidateCount: classifiedWorkflows.length,
      }
      this.recordDiagnostic(diagnostic)
      this.removeInconclusiveWidget()
      return AuthenticationScanOutcome.Inconclusive
    }
    const { snapshot } = verdict
    const selected = classifiedWorkflows[snapshot.observationIndex]
    if (response.pilotCapability === 'hidden') {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.RustAdmission,
        outcome: AuthenticationDiagnosticGateOutcome.Hidden,
        candidateCount: classifiedWorkflows.length,
      }
      this.recordDiagnostic(diagnostic)
      removeScannedWidget()
      return AuthenticationScanOutcome.Removed
    }
    if (!selected) {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.RustAdmission,
        outcome: AuthenticationDiagnosticGateOutcome.Missing,
        candidateCount: classifiedWorkflows.length,
      }
      this.recordDiagnostic(diagnostic)
      removeScannedWidget()
      return AuthenticationScanOutcome.Removed
    }
    const vaultConnection = await workflowUi.loadPilotVaultConnection()
    if (sequence !== this.request.scanState.sequence)
      return AuthenticationScanOutcome.Stale
    const nookTypedArgs0_1: Parameters<
      typeof authenticationWidgetRenderer.renderWidget
    >[0] = {
      authenticatorSetupSnapshot: setupSnapshot,
      snapshot,
      workflow: selected.observation,
      facts: response.selectedFacts.facts,
      loginMatches,
      vaultConnection,
      factsBindingToken: response.factsBindingToken,
      savedLoginActionAvailable: response.savedLoginActionAvailable,
    }
    if (
      new WidgetVaultPresentationProjection(nookTypedArgs0_1).state().kind !==
      WidgetVaultPresentationKind.Unavailable
    )
      passive.snapshotDelivered()
    if (
      !(await this.checkpoint.canPublishAfterMutations(revision)) ||
      sequence !== this.request.scanState.sequence
    )
      return AuthenticationScanOutcome.Stale
    await authenticationWidgetRenderer.renderWidget(nookTypedArgs0_1)
    const diagnostic: AuthenticationDiagnosticObservation = {
      gate: AuthenticationDiagnosticGate.WidgetRendering,
      outcome: AuthenticationDiagnosticGateOutcome.Rendered,
      candidateCount: classifiedWorkflows.length,
    }
    this.recordDiagnostic(diagnostic)
    return AuthenticationScanOutcome.Rendered
  }

  scanAndRender(): Promise<void> {
    return this.runScan(false)
  }

  private runScan(previous: PassiveLoginScan | false): Promise<void> {
    this.fields.refresh()
    this.idleEvidence.reset()
    const passive = new PassiveLoginScan(previous)
    this.lastScan = passive
    const generatorContext: AuthenticationScanRenderLifecycleGeneratorContext =
      { self: this }
    return Effect.runPromise(
      Effect.gen(generatorContext, function* () {
        const outcome = yield* Effect.promise(() =>
          this.performScanAndRender(passive),
        )
        switch (outcome) {
          case AuthenticationScanOutcome.Inconclusive: {
            const sequence = scanState.sequence
            this.focusedDiscoverySequence = sequence
            const rendered = yield* Effect.promise(() =>
              this.renderFocusedField(sequence),
            )
            switch (sequence === scanState.sequence) {
              case false:
                return
              case true:
                break
            }
            switch (rendered) {
              case FocusedUiDisposition.Unavailable:
                break
              case FocusedUiDisposition.Ready:
                passive.rememberMount()
                break
            }
            break
          }
          case AuthenticationScanOutcome.Rendered:
            passive.rememberMount()
            break
          case AuthenticationScanOutcome.Removed:
          case AuthenticationScanOutcome.Stale:
          case AuthenticationScanOutcome.Suppressed:
          case AuthenticationScanOutcome.Watching:
            break
        }
      }),
    )
  }

  schedule(mutations?: AuthenticationMutationBatch): void {
    if (
      Array.isArray(mutations) &&
      mutations.length > 0 &&
      !mutations.some(
        authenticationFactObserver.authenticationFactMutationRequiresScan.bind(
          authenticationFactObserver,
        ),
      )
    ) {
      return
    }
    this.focusedDiscoverySequence = -1
    // Any explicit wake wins, even if a DOM update shares this timer.
    this.lastScan = false
    this.enqueue()
  }

  private enqueue(): void {
    const { scanState } = this.request
    if (scanState.scheduleState.kind === ScanScheduleKind.Scheduled) {
      window.clearTimeout(scanState.scheduleState.timer)
    }
    const delay = scanState.remainingScanDelay(
      AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS,
    )
    scanState.scheduleTimer(
      window.setTimeout(() => {
        scanState.clearPendingTimer()
        void this.runScan(this.lastScan)
      }, delay),
    )
  }

  handleMutations(records: AuthenticationMutationBatch): void {
    this.checkpoint.revision++
    if (!this.requiresWorkflowObservation()) {
      const changes = idleDiscoveryChanges(records)
      if (!changes.length) return
      if (this.fields.changed(changes)) this.invalidateAndSchedule()
      else this.idleEvidence.observe(changes)
      return
    }
    // Focused UI can close before a scheduled full scan resets idle evidence.
    this.idleEvidence.discardLabelReferences()
    if (this.checkpoint.present && this.checkpoint.changed()) return
    if (widgetState.host.kind === WidgetHostKind.Attached) {
      const mountedHost = widgetState.host.mountedElement
      const mountedHostWasRemoved = records.some(
        (record) =>
          record.type === 'childList' &&
          !mountedHost.isConnected &&
          [...record.removedNodes].some((node) => node === mountedHost),
      )
      if (mountedHostWasRemoved) {
        this.invalidateRenderedAuthenticationAction()
        widgetState.clearRenderedWidget()
        this.schedule()
        return
      }
    }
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
    this.request.scanState.invalidatePendingScan()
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
        this.schedule()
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
        this.schedule()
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
    if (this.lastScan && this.lastScan.allowsMutation(records)) this.enqueue()
    else this.schedule()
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
    const dispositionRequest: Parameters<
      typeof authenticationControlActivationDisposition
    >[0] = {
      controlTouchesRenderedWorkflow:
        boundary instanceof Node && boundary.contains(control),
      controlBelongsToMountedWidget: authenticationWidgetOwnsControl({
        lightTreeContainsControl: Boolean(
          mountedHost && mountedHost.contains(control),
        ),
        shadowTreeContainsControl: Boolean(
          mountedHost && event.composedPath().includes(mountedHost),
        ),
      }),
      credentialActuation: widgetState.credentialActuation,
    }
    if (
      authenticationControlActivationDisposition(dispositionRequest) !==
      AuthenticationControlActivationDisposition.Invalidate
    ) {
      return
    }
    this.invalidateRenderedAuthenticationAction()
    this.request.scanState.invalidatePendingScan()
    removeScannedWidget()
    this.schedule()
  }

  private invalidateRenderedAuthenticationAction(): void {
    widgetState.busy = false
    authenticatorInteraction.cancelPendingAuthenticatorPickerRequest()
    loginPasskeyInteraction.cancelPendingLoginPickerRequest()
  }
}

const authenticationDiagnosticChannelRequest = {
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
const authenticationScanRenderLifecycleRequest: AuthenticationScanRenderLifecycleRequest =
  { scanState }
const authenticationScanRenderLifecycle = new AuthenticationScanRenderLifecycle(
  authenticationScanRenderLifecycleRequest,
)
const namecheapWidgetDisplayGate = new NamecheapWidgetDisplayGate()

function handleViewportChange(): void {
  if (widgetState.host.kind !== WidgetHostKind.Attached) return
  const host = widgetState.host.mountedElement
  const rect = host.getBoundingClientRect()
  const clampRequest: Parameters<
    typeof authenticationWidgetPosition.clampWidgetPosition
  >[0] = {
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
  }
  const position =
    authenticationWidgetPosition.clampWidgetPosition(clampRequest)
  widgetState.setPosition(position)
  const applyRequest: Parameters<
    typeof authenticationWidgetPosition.applyWidgetPosition
  >[0] = {
    host,
    position,
  }
  authenticationWidgetPosition.applyWidgetPosition(applyRequest)
}

scanState.schedule = authenticationScanRenderLifecycle.schedule.bind(
  authenticationScanRenderLifecycle,
)

document.addEventListener(
  'submit',
  loginSaveInteraction.captureSubmissionIntent,
  true,
)
document.addEventListener(
  'click',
  loginSaveInteraction.captureSubmissionIntent,
  true,
)
document.addEventListener(
  'keydown',
  loginSaveInteraction.captureSubmissionIntent,
  true,
)

void runAfterCompanionWasmReady({
  companionWasmReady: companionWasmReadiness.waitForExtensionClassification(),
  start: async () => {
    if (await simpleVaultRuntime.isRuntimeNookVaultAppUrl(location.href)) {
      document.removeEventListener(
        'submit',
        loginSaveInteraction.captureSubmissionIntent,
        true,
      )
      document.removeEventListener(
        'click',
        loginSaveInteraction.captureSubmissionIntent,
        true,
      )
      document.removeEventListener(
        'keydown',
        loginSaveInteraction.captureSubmissionIntent,
        true,
      )
      loginSaveInteraction.discardSubmissionCapture()
      return
    }
    const focused = editableField(document.activeElement)
    if (focused) {
      focusedCredentialTargetSensor.retain(focused)
      personalFillTargetSensor.retain(focused)
    }
    void authenticationScanRenderLifecycle.scanAndRender()
    loginSaveInteraction.rememberSubmissionPasswordFields()
    loginSaveInteraction.enableSubmissionCapture()
    document.addEventListener(
      'click',
      (event) => {
        authenticationScanRenderLifecycle.observeField(event)
        authenticationScanRenderLifecycle.handleAuthenticationControlActivation(
          event,
        )
        if (!namecheapWidgetDisplayGate.observeDrawerActivation(event)) return
        authenticationScanRenderLifecycle.schedule()
      },
      true,
    )

    document.addEventListener(
      'focusin',
      authenticationScanRenderLifecycle.observeField.bind(
        authenticationScanRenderLifecycle,
      ),
      true,
    )
    const observer = new MutationObserver((mutations) => {
      loginSaveInteraction.rememberSubmissionPasswordMutations(mutations)
      authenticationScanRenderLifecycle.handleMutations(mutations)
    })
    const observerOptions: MutationObserverInit = {
      ...authenticationFactObserverOptions,
      attributeFilter: [...AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER],
    }
    observer.observe(document.documentElement, observerOptions)
    authenticationFactObserver.observeAuthenticationSubmitValueAssignments(
      authenticationScanRenderLifecycle.schedule.bind(
        authenticationScanRenderLifecycle,
      ),
    )
    const handleWindowMessage = (
      event: MessageEvent<AuthenticationSourceMessage>,
    ) => {
      if (
        !authenticationRouteBrowser.isAuthenticationRouteHistoryMessage(
          event,
        ) &&
        !authenticationFactObserver.isAuthenticationSubmitValueMessage(event)
      ) {
        return
      }
      authenticationScanRenderLifecycle.schedule()
    }
    window.addEventListener('message', handleWindowMessage)
    window.addEventListener('pageshow', (event) => {
      if (event.persisted) loginSaveInteraction.pendingSaveStaged()
    })
    for (const eventName of AUTHENTICATION_VIEWPORT_EVENTS) {
      const options: AddEventListenerOptions = {
        capture: eventName === 'scroll',
        passive: true,
      }
      window.addEventListener(eventName, handleViewportChange, options)
    }
  },
})

type AuthenticationScanRenderLifecycleGeneratorContext = {
  readonly self: AuthenticationScanRenderLifecycle
}
