import { Effect } from 'effect'
import {
  FocusedSurfaceKind,
  FocusedUiDisposition,
  focusedCredentialInteraction,
  focusedCredentialTargetSensor,
} from './focused-credential-interaction'
import {
  PersonalFillDisposition,
  PersonalFillSurfaceKind,
  personalFillInteraction,
  personalFillTargetSensor,
} from './personal-fill-interaction'
import { removeScannedWidget } from './message-router'
import { autofillActivity } from './state'

/** Focus can change independently on a page with no current workflow. */
export class FocusedFillController {
  private settled = -1

  retain(field: HTMLInputElement): void {
    focusedCredentialTargetSensor.retain(field)
    personalFillTargetSensor.retain(field)
  }

  get ready(): boolean {
    return this.settled === autofillActivity.sequence
  }

  removeInconclusiveWidget(): void {
    if (
      focusedCredentialInteraction.hasSurface === FocusedSurfaceKind.Empty &&
      personalFillInteraction.hasSurface === PersonalFillSurfaceKind.Empty
    )
      removeScannedWidget()
  }

  private readonly context: FocusedFillControllerContext = { self: this }
  present = Effect.fn(this.context, function* (sequence: number) {
    this.settled = sequence
    const rendered = yield* Effect.promise(() =>
      focusedCredentialInteraction.tryRender(),
    )
    if (
      rendered === FocusedUiDisposition.Unavailable &&
      sequence === autofillActivity.sequence
    ) {
      const personal = yield* Effect.promise(() =>
        personalFillInteraction.tryRender(),
      )
      if (
        personal === PersonalFillDisposition.Unavailable &&
        sequence === autofillActivity.sequence
      )
        removeScannedWidget()
    }
    return rendered
  })
}

interface FocusedFillControllerContext {
  readonly self: FocusedFillController
}
