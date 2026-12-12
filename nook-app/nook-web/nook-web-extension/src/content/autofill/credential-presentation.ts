import { Effect } from 'effect'
import { AuthenticationWorkflowSnapshotResponseKind } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { AuthenticationWorkflowClassification } from '../../../../nook-web-shared/src/extension/password-form-classified-observations'
import {
  passwordFieldDiscovery,
  passwordFormInteraction,
} from '../../../../nook-web-shared/src/extension/password-forms'
import {
  NamecheapWidgetDisplayEligibility,
  NamecheapWidgetDisplayGate,
} from '../../lib/auth-widget-policy'
import { pageQrCapture } from '../../lib/page-qr-capture'
import {
  AuthenticationWorkflowSnapshotMessageType,
  MAX_AUTHENTICATION_WORKFLOW_TRANSPORT_OBSERVATIONS,
} from '../../lib/auth-workflow-messages'
import {
  RuntimeMessageDeliveryKind,
  authenticationRuntimeTransport,
} from './login-passkey-actions'
import { removeScannedWidget } from './message-router'
import { widgetState } from './state'
import {
  WidgetVaultPresentationProjection,
  WidgetVaultPresentationKind,
} from './widget-presentation-state'
import { authenticationWidgetRenderer } from './widget-rendering'
import { workflowUi } from './workflow-ui'
import type { PassiveLoginScan } from './passive-login-scan'
import type { SavePresentationController } from './save-presentation'
import type { EnrollmentPresentationController } from './enrollment-presentation'
import type { FocusedFillController } from './focused-fill'
import {
  AuthenticationDiagnosticGate,
  AuthenticationDiagnosticGateOutcome,
  type AuthenticationDiagnosticObservation,
} from './authentication-diagnostics'
import { PresentationOutcome, type PresentationScope } from './presentation'

interface CredentialPresentationDependencies {
  readonly save: SavePresentationController
  readonly enrollment: EnrollmentPresentationController
  readonly focused: FocusedFillController
}

interface CredentialObservation {
  readonly scope: PresentationScope
  readonly passive: PassiveLoginScan
}

/** Classify actual input and passkey surfaces, then publish only a current Rust selection. */
export class CredentialPresentationController {
  readonly displayGate = new NamecheapWidgetDisplayGate()
  constructor(private readonly owners: CredentialPresentationDependencies) {}

  private readonly context: CredentialPresentationControllerContext = {
    self: this,
  }
  present = Effect.fn(
    this.context,
    function* ({ scope, passive }: CredentialObservation) {
      yield* Effect.promise(() =>
        passwordFieldDiscovery.prepareCompanionClassification(document),
      )
      if (!scope.current()) return PresentationOutcome.Stale
      const enrollment = yield* this.owners.enrollment.observe(scope)
      if (!enrollment) return PresentationOutcome.Stale
      scope.checkpoint.observePage()
      const { setupSnapshot, enrollmentHints } = enrollment
      const companionPoliciesRequest: Parameters<
        typeof passwordFormInteraction.prepareCompanionWorkflowPolicies
      >[0] = {
        authenticatorSetupHint: enrollmentHints.qr,
        backupCodesHint: enrollmentHints.backupCodes,
        isCurrent: () => scope.current(),
      }
      passive.observe(companionPoliciesRequest)
      const canObserveWorkflow =
        passwordFieldDiscovery.usernameEvidenceAvailable
      if (canObserveWorkflow && !passive.candidate) {
        yield* Effect.promise(() =>
          passwordFormInteraction.prepareCompanionWorkflowPolicies(
            companionPoliciesRequest,
          ),
        )
      }
      if (!scope.current()) return PresentationOutcome.Stale
      const reserved = yield* this.owners.save.pendingOffer(scope)
      if (reserved !== PresentationOutcome.Inconclusive) return reserved
      if (!canObserveWorkflow) {
        removeScannedWidget()
        return PresentationOutcome.Removed
      }
      if (passive.candidate) {
        if (
          pageQrCapture.authenticationAuthenticatorSetupSnapshotIsCurrent(
            setupSnapshot,
          ) &&
          passive.retain()
        )
          return PresentationOutcome.Suppressed
        yield* Effect.promise(() =>
          passwordFormInteraction.prepareCompanionWorkflowPolicies(
            companionPoliciesRequest,
          ),
        )
        if (!scope.current()) return PresentationOutcome.Stale
      }
      const workflowForms = passwordFormInteraction
        .summarizeAuthenticationWorkflowForms()
        .slice(0, MAX_AUTHENTICATION_WORKFLOW_TRANSPORT_OBSERVATIONS)
      if (!widgetState.googleLoginContinuation.idle) {
        yield* Effect.promise(() =>
          widgetState.googleLoginContinuation.observe(workflowForms),
        )
        if (!scope.current()) return PresentationOutcome.Stale
      }
      const workflowFormsDiagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.WorkflowFormDiscovery,
        outcome:
          workflowForms.length === 0
            ? AuthenticationDiagnosticGateOutcome.Empty
            : AuthenticationDiagnosticGateOutcome.CandidatesFound,
        candidateCount: workflowForms.length,
      }
      scope.record(workflowFormsDiagnostic)

      // A credential challenge has priority over recovery instructions on an OTP form.
      if (
        !workflowForms.length &&
        (enrollmentHints.qr === 'present' || enrollmentHints.backupCodes)
      )
        return yield* this.owners.enrollment.present(enrollment)
      const namecheapWidgetDisplayGate = this.displayGate
      if (workflowForms.length === 0) {
        this.owners.focused.removeInconclusiveWidget()
        return PresentationOutcome.Inconclusive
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
        scope.record(diagnostic)
        removeScannedWidget()
        return PresentationOutcome.Suppressed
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
      scope.record(classifiedDiagnostic)
      if (classifiedWorkflows.length === 0) {
        this.owners.focused.removeInconclusiveWidget()
        return PresentationOutcome.Inconclusive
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
      const delivery = yield* Effect.promise(() =>
        authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage(
          message,
        ),
      )
      if (!scope.current()) return PresentationOutcome.Stale
      if (delivery.kind === RuntimeMessageDeliveryKind.Unavailable) {
        const diagnostic: AuthenticationDiagnosticObservation = {
          gate: AuthenticationDiagnosticGate.RuntimeTransport,
          outcome: AuthenticationDiagnosticGateOutcome.Unavailable,
          candidateCount: classifiedWorkflows.length,
        }
        scope.record(diagnostic)
        removeScannedWidget()
        return PresentationOutcome.Removed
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
        scope.record(diagnostic)
        this.owners.focused.removeInconclusiveWidget()
        return PresentationOutcome.Inconclusive
      }
      const { snapshot } = verdict
      const selected = classifiedWorkflows[snapshot.observationIndex]
      if (response.pilotCapability === 'hidden') {
        const diagnostic: AuthenticationDiagnosticObservation = {
          gate: AuthenticationDiagnosticGate.RustAdmission,
          outcome: AuthenticationDiagnosticGateOutcome.Hidden,
          candidateCount: classifiedWorkflows.length,
        }
        scope.record(diagnostic)
        removeScannedWidget()
        return PresentationOutcome.Removed
      }
      if (!selected) {
        const diagnostic: AuthenticationDiagnosticObservation = {
          gate: AuthenticationDiagnosticGate.RustAdmission,
          outcome: AuthenticationDiagnosticGateOutcome.Missing,
          candidateCount: classifiedWorkflows.length,
        }
        scope.record(diagnostic)
        removeScannedWidget()
        return PresentationOutcome.Removed
      }
      const vaultConnection = yield* Effect.promise(() =>
        workflowUi.loadPilotVaultConnection(),
      )
      if (!scope.current()) return PresentationOutcome.Stale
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
        !(yield* Effect.promise(() =>
          scope.checkpoint.canPublishAfterMutations(scope.revision),
        )) ||
        !scope.current()
      )
        return PresentationOutcome.Stale
      yield* Effect.promise(() =>
        authenticationWidgetRenderer.renderWidget(nookTypedArgs0_1),
      )
      if (!scope.current()) return PresentationOutcome.Stale
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.WidgetRendering,
        outcome: AuthenticationDiagnosticGateOutcome.Rendered,
        candidateCount: classifiedWorkflows.length,
      }
      scope.record(diagnostic)
      return PresentationOutcome.Rendered
    },
  )
}

interface CredentialPresentationControllerContext {
  readonly self: CredentialPresentationController
}
