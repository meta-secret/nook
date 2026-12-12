import { Effect } from 'effect'
import { loginSaveInteraction, PendingSaveOfferLoadKind } from './login-save'
import {
  SaveOfferDisplayKind,
  SavePageWatchKind,
  WidgetWorkflowKeyKind,
  saveOfferState,
  widgetState,
} from './state'
import {
  AuthenticationDiagnosticGate,
  AuthenticationDiagnosticGateOutcome,
  type AuthenticationDiagnosticObservation,
} from './authentication-diagnostics'
import { PresentationOutcome, type PresentationScope } from './presentation'

/** A pending save owns its watch and offer until dismissal, confirmation or expiry. */
export class SavePresentationController {
  get active(): boolean {
    return (
      saveOfferState.display.kind === SaveOfferDisplayKind.Visible ||
      saveOfferState.watch.kind === SavePageWatchKind.Watching
    )
  }

  present = Effect.fnUntraced(function* (scope: PresentationScope) {
    if (saveOfferState.display.kind === SaveOfferDisplayKind.Visible) {
      const { offer } = saveOfferState.display
      if (
        widgetState.workflowKey.kind !== WidgetWorkflowKeyKind.Assigned ||
        widgetState.workflowKey.key !== `save:${offer.offerId}`
      ) {
        const rendered = yield* Effect.promise(() =>
          loginSaveInteraction.renderSaveOfferWidget(offer),
        )
        if (!rendered || !scope.current()) return PresentationOutcome.Stale
      }
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.WidgetRendering,
        outcome: AuthenticationDiagnosticGateOutcome.Rendered,
        candidateCount: 0,
      }
      scope.record(diagnostic)
      return PresentationOutcome.Rendered
    }
    if (saveOfferState.watch.kind === SavePageWatchKind.Watching) {
      void loginSaveInteraction.evaluatePendingSaveEvidence()
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      scope.record(diagnostic)
      return PresentationOutcome.Watching
    }

    return PresentationOutcome.Suppressed
  })

  pendingOffer = Effect.fnUntraced(function* (scope: PresentationScope) {
    const pendingOffer = yield* Effect.promise(() =>
      loginSaveInteraction.loadPendingSaveOffer(),
    )
    if (!scope.current()) return PresentationOutcome.Stale
    if (pendingOffer.kind === PendingSaveOfferLoadKind.Loaded) {
      loginSaveInteraction.beginPendingSaveWatch(pendingOffer.offer)
      const diagnostic: AuthenticationDiagnosticObservation = {
        gate: AuthenticationDiagnosticGate.Scan,
        outcome: AuthenticationDiagnosticGateOutcome.Skipped,
        candidateCount: 0,
      }
      scope.record(diagnostic)
      return PresentationOutcome.Watching
    }

    return PresentationOutcome.Inconclusive
  })
}
