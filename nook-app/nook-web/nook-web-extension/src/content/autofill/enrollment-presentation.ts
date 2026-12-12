import { Effect } from 'effect'
import { CompanionWasmSessionMessageType } from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import { passwordFieldDiscovery } from '../../../../nook-web-shared/src/extension/password-forms'
import { AuthenticationObservationPurpose } from '../../lib/authentication-observation-purpose'
import {
  recoveryInstructionSelector,
  recoveryCopyObservation,
} from '../../lib/backup-code-candidates'
import {
  pageQrCapture,
  type AuthenticationAuthenticatorSetupSnapshot,
} from '../../lib/page-qr-capture'
import { authenticatorEnrollmentInteraction } from '../enrollment-flow'
import { sidePanelPageChangeNotice } from './side-panel-page-authenticator-setup'
import { authenticationSurfaceObservation } from './authentication-surface-observation'
import { authenticatorInteraction } from './authenticator-actions'
import {
  RuntimeMessageDeliveryKind,
  loginPasskeyInteraction,
  authenticationRuntimeTransport,
} from './login-passkey-actions'
import { removeScannedWidget } from './message-router'
import { authenticationWidgetRenderer } from './widget-rendering'
import { workflowUi } from './workflow-ui'
import {
  AuthenticationDiagnosticGate,
  AuthenticationDiagnosticGateOutcome,
  type AuthenticationDiagnosticObservation,
} from './authentication-diagnostics'
import { PresentationOutcome, type PresentationScope } from './presentation'

interface EnrollmentEvidence {
  readonly scope: PresentationScope
  readonly setupSnapshot: AuthenticationAuthenticatorSetupSnapshot
  readonly enrollmentHints: ReturnType<
    typeof authenticatorEnrollmentInteraction.detectEnrollmentHintsFromRecoveryCopy
  >
  readonly recoveryCopy: ReturnType<
    typeof recoveryCopyObservation.authenticationRecoveryEvidence
  >['copy']
}

/** Observe setup metadata only for a credential decision or a possible setup source. */
export class EnrollmentPresentationController {
  get hasSource(): boolean {
    return (
      sidePanelPageChangeNotice.hasSetup ||
      Boolean(document.querySelector(recoveryInstructionSelector)) ||
      pageQrCapture.hasSetupSource()
    )
  }

  observe = Effect.fnUntraced(function* (scope: PresentationScope) {
    yield* Effect.promise(() =>
      recoveryCopyObservation.prepareAuthenticationRecoveryEvidence(
        AuthenticationObservationPurpose.PassiveScan,
      ),
    )
    if (!scope.current()) return false as const
    const setupSnapshot = yield* Effect.promise(() =>
      pageQrCapture.prepareAuthenticationAuthenticatorSetupObservation(
        AuthenticationObservationPurpose.PassiveScan,
      ),
    )
    if (!scope.current()) return false as const
    if (
      !pageQrCapture.authenticationAuthenticatorSetupSnapshotIsCurrent(
        setupSnapshot,
      )
    ) {
      if (authenticationSurfaceObservation.hasCredentialSurface(document))
        scope.refresh()
      return false as const
    }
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

    const evidence: EnrollmentEvidence = {
      scope,
      setupSnapshot,
      enrollmentHints,
      recoveryCopy,
    }
    return evidence
  })

  private readonly context: EnrollmentPresentationControllerContext = {
    self: this,
  }
  standalone = Effect.fn(this.context, function* (scope: PresentationScope) {
    const evidence = yield* this.observe(scope)
    if (!evidence) return PresentationOutcome.Stale
    const { enrollmentHints } = evidence
    if (enrollmentHints.qr !== 'present' && !enrollmentHints.backupCodes)
      return PresentationOutcome.Inconclusive
    // A real standalone offer still needs fresh checkpoint evidence from Rust.
    const classification = passwordFieldDiscovery.nextClassification
    yield* Effect.promise(() =>
      passwordFieldDiscovery.prepareCompanionClassification(document),
    )
    if (!scope.current()) return PresentationOutcome.Stale
    if (!passwordFieldDiscovery.classificationIsCurrent(classification)) {
      removeScannedWidget()
      return PresentationOutcome.Removed
    }
    scope.checkpoint.observePage()
    return yield* this.present(evidence)
  })

  present = Effect.fnUntraced(function* ({
    scope,
    enrollmentHints,
    setupSnapshot,
    recoveryCopy,
  }: EnrollmentEvidence) {
    const request: Parameters<
      typeof authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage
    >[0] = {
      type: CompanionWasmSessionMessageType.AuthenticationEnrollmentWorkflowMatch,
      payload: {
        // This existing generated enrollment ABI requires a boolean scalar.
        authenticatorSetupHint: enrollmentHints.qr === 'present',
        backupCodesCopy: recoveryCopy,
        manualCheckpointPresent: scope.checkpoint.present,
      },
    }
    const enrollmentMatchDelivery = yield* Effect.promise(() =>
      authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage(request),
    )
    if (!scope.current()) return PresentationOutcome.Stale
    if (
      enrollmentMatchDelivery.kind === RuntimeMessageDeliveryKind.Unavailable ||
      typeof enrollmentMatchDelivery.response !== 'object' ||
      !('kind' in enrollmentMatchDelivery.response)
    ) {
      removeScannedWidget()
      return PresentationOutcome.Removed
    }
    const enrollmentMatch = enrollmentMatchDelivery.response
    if (enrollmentMatch.kind !== 'matched') {
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.RustAdmission,
        outcome: AuthenticationDiagnosticGateOutcome.Rejected,
        candidateCount: 0,
      }
      scope.record(diagnostic)
      removeScannedWidget()
      return PresentationOutcome.Removed
    }
    if (
      !('pilotCapability' in enrollmentMatch) ||
      enrollmentMatch.pilotCapability !== 'propose-action'
    ) {
      removeScannedWidget()
      return PresentationOutcome.Removed
    }
    authenticatorInteraction.cancelPendingAuthenticatorPickerRequest()
    loginPasskeyInteraction.cancelPendingLoginPickerRequest()
    const vaultConnection = yield* Effect.promise(() =>
      workflowUi.loadPilotVaultConnection(),
    )
    if (!scope.current()) return PresentationOutcome.Stale
    const nookTypedArgs0_0: Parameters<
      typeof authenticationWidgetRenderer.renderEnrollmentWidget
    >[0] = {
      authenticatorSetupSnapshot: setupSnapshot,
      hints: enrollmentHints,
      snapshot: enrollmentMatch.snapshot,
      vaultConnection,
    }
    if (
      !(yield* Effect.promise(() =>
        scope.checkpoint.canPublishAfterMutations(scope.revision),
      )) ||
      !scope.current()
    )
      return PresentationOutcome.Stale
    authenticationWidgetRenderer.renderEnrollmentWidget(nookTypedArgs0_0)
    const diagnostic: AuthenticationDiagnosticObservation = {
      gate: AuthenticationDiagnosticGate.WidgetRendering,
      outcome: AuthenticationDiagnosticGateOutcome.Rendered,
      candidateCount: 0,
    }
    scope.record(diagnostic)
    return PresentationOutcome.Rendered
  })
}

interface EnrollmentPresentationControllerContext {
  readonly self: EnrollmentPresentationController
}
