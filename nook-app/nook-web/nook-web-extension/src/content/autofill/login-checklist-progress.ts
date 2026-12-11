import type { AuthenticationOutcomeObservationView } from '../../lib/outcome-evidence-messages'
import { LoginChecklistMountKind, type LoginChecklistMountState } from './state'
import { Effect } from 'effect'
import type {
  AuthenticationLoginChecklistActivity,
  AuthenticationLoginChecklistObservation,
  AuthenticationLoginChecklistPresentation,
  AuthenticationLoginChecklistState,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import type { PasswordFormObservation } from '../../../../nook-web-shared/src/extension/password-forms'
import { CompanionWasmSessionMessageType } from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  CompanionWasmRuntimeDeliveryKind,
  sendLoginChecklistProjection,
  type LoginChecklistProjectionRequest,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-transport'
import {
  LoginChecklistRendering,
  type LoginChecklistSurface,
} from './login-checklist-rendering'
import {
  authenticationOutcomeObservation,
  AuthenticationOutcomeReadKind,
  type AuthenticationOutcomeObservationContext,
} from './authentication-outcome-observation'
import {
  OUTCOME_EVIDENCE_POLL_MS,
  OUTCOME_EVIDENCE_TIMEOUT_MS,
} from './workflow-ui'
import {
  PilotAttemptLoadKind,
  PilotAttemptMessageType,
  type PilotAttemptLoad,
  type PilotAttemptMessage,
} from '../../lib/pilot-attempt-messages'

/** The service worker keeps the attempt across the reload a submit often causes. */
async function sendPilotAttempt(
  message: PilotAttemptMessage,
): Promise<PilotAttemptLoad> {
  const none: PilotAttemptLoad = { kind: PilotAttemptLoadKind.None }
  try {
    const response: PilotAttemptLoad = await chrome.runtime.sendMessage(message)
    return response || none
  } catch {
    return none
  }
}

type LoginChecklistMount = {
  surface: LoginChecklistSurface
  control: HTMLButtonElement
  workflow: PasswordFormObservation
}

enum ChecklistActionLifecycle {
  Active = 'active',
  Cancelled = 'cancelled',
}
enum ChecklistEvaluation {
  Idle = 'idle',
  Running = 'running',
  Recheck = 'recheck',
}
enum ChecklistWatchKind {
  Stopped = 'stopped',
  Watching = 'watching',
}
type ChecklistWatch =
  | { kind: ChecklistWatchKind.Stopped }
  | {
      kind: ChecklistWatchKind.Watching
      timer: number
      observer: MutationObserver
      expiresAt: number
    }
enum ChecklistMountLifecycle {
  Mounted = 'mounted',
  Disposed = 'disposed',
}
enum ChecklistOwnership {
  Current = 'current',
  Replaced = 'replaced',
  Disposed = 'disposed',
}
enum ChecklistPresentationMode {
  Initial = 'initial',
  Activity = 'activity',
}
enum ChecklistProjectionFailureCode {
  Unavailable = 'projection-unavailable',
}
type ChecklistProjectionFailureContext = {
  operation: CompanionWasmSessionMessageType.ProjectAuthenticationLoginChecklist
}
class ChecklistProjectionFailure extends Error {
  readonly code = ChecklistProjectionFailureCode.Unavailable
  constructor(readonly context: ChecklistProjectionFailureContext) {
    super(ChecklistProjectionFailureCode.Unavailable)
  }
}

/** Owns one actual action's browser resources and pending evaluation. */
class LoginChecklistAction {
  lifecycle = ChecklistActionLifecycle.Active
  evaluation = ChecklistEvaluation.Idle
  waitingEvidence?: string
  private resources: ChecklistWatch = { kind: ChecklistWatchKind.Stopped }
  constructor(readonly context: AuthenticationOutcomeObservationContext) {}

  /** An action that starts now on the current page. */
  static fresh(): LoginChecklistAction {
    const context: AuthenticationOutcomeObservationContext = {
      startedAt: Date.now(),
      authPath: location.pathname,
      sawMutation: false,
    }
    return new LoginChecklistAction(context)
  }

  get watchLifecycle(): ChecklistActionLifecycle {
    switch (
      this.resources.kind === ChecklistWatchKind.Watching &&
      Date.now() >= this.resources.expiresAt
    ) {
      case true:
        return ChecklistActionLifecycle.Cancelled
      case false:
        return this.lifecycle
    }
  }
  watch(evaluate: () => void): void {
    switch (this.resources.kind) {
      case ChecklistWatchKind.Watching:
        return
      case ChecklistWatchKind.Stopped:
        break
    }
    // Rust owns the outcome at the evidence deadline. Allow one more window
    // for delayed ticks and transport, including on resumed submissions.
    const now = Date.now()
    const evidenceDeadline =
      Math.min(now, this.context.startedAt) + OUTCOME_EVIDENCE_TIMEOUT_MS
    const expiresAt =
      Math.max(now, evidenceDeadline) + OUTCOME_EVIDENCE_TIMEOUT_MS
    const observer = new MutationObserver(() => {
      this.context.sawMutation = true
      evaluate()
    })
    const options: MutationObserverInit = {
      childList: true,
      subtree: true,
      attributes: true,
    }
    observer.observe(document.documentElement, options)
    const timer = window.setInterval(evaluate, OUTCOME_EVIDENCE_POLL_MS)
    this.resources = {
      kind: ChecklistWatchKind.Watching,
      timer,
      observer,
      expiresAt,
    }
    evaluate()
  }
  stop(): void {
    switch (this.resources.kind) {
      case ChecklistWatchKind.Stopped:
        return
      case ChecklistWatchKind.Watching:
        window.clearInterval(this.resources.timer)
        this.resources.observer.disconnect()
        this.resources = { kind: ChecklistWatchKind.Stopped }
    }
  }
  cancel(): void {
    this.lifecycle = ChecklistActionLifecycle.Cancelled
    this.stop()
  }
  finishEvaluation(evaluate: () => void): void {
    const recheck = this.evaluation === ChecklistEvaluation.Recheck
    this.evaluation = ChecklistEvaluation.Idle
    if (recheck && this.resources.kind === ChecklistWatchKind.Watching)
      evaluate()
  }
}

type ChecklistPresentationDelivery = {
  action: LoginChecklistAction
  presentation: AuthenticationLoginChecklistPresentation
  mode: ChecklistPresentationMode
}
type ChecklistPresentationRequest = {
  action: LoginChecklistAction
  observation: AuthenticationLoginChecklistObservation
  mode: ChecklistPresentationMode
}
type ChecklistPageFacts = Omit<
  AuthenticationOutcomeObservationView,
  'elapsedMs'
> & { pathname: string }
type ChecklistOutcomeSample = {
  action: LoginChecklistAction
  observation: AuthenticationOutcomeObservationView
  evidence: string
}
type ChecklistExecution = { readonly self: LoginChecklistProgress }

/** Owns only mounted login presentation and the existing non-secret result observation. */
export class LoginChecklistProgress {
  private readonly rendering: LoginChecklistRendering
  private state: AuthenticationLoginChecklistState = {
    kind: 'Activity',
    activity: 'Ready',
  }
  private action = LoginChecklistAction.fresh()
  private lifecycle = ChecklistMountLifecycle.Mounted
  // The last state sent to the service worker, so polling does not resend it.
  private remembered = ''
  private initialReady = false

  get canRetainPassiveSurface(): boolean {
    return (
      this.initialReady &&
      this.ownership(this.action) === ChecklistOwnership.Current
    )
  }

  constructor(private readonly mount: LoginChecklistMount) {
    this.rendering = new LoginChecklistRendering(mount.surface)
  }

  async initialize(): Promise<void> {
    this.initialReady = false
    const load: PilotAttemptMessage = { type: PilotAttemptMessageType.Load }
    const saved = await sendPilotAttempt(load)
    const ready: ChecklistPresentationRequest = {
      action: this.action,
      observation: { kind: 'Activity', activity: 'Ready' },
      mode: ChecklistPresentationMode.Initial,
    }
    switch (saved.kind) {
      case PilotAttemptLoadKind.None:
        return this.present(ready)
      case PilotAttemptLoadKind.Found: {
        // Only a page that comes back showing the site's error continues the
        // attempt; the next step of a multi-step login starts fresh.
        if (
          authenticationOutcomeObservation.siteErrorMessage(this.mount.workflow)
            .length === 0
        ) {
          const clear: PilotAttemptMessage = {
            type: PilotAttemptMessageType.Clear,
          }
          void sendPilotAttempt(clear)
          return this.present(ready)
        }
        this.state = saved.attempt.state
        const context: AuthenticationOutcomeObservationContext = {
          startedAt: saved.attempt.startedAt,
          authPath: saved.attempt.authPath,
          sawMutation: false,
        }
        this.action = new LoginChecklistAction(context)
        const resumed: ChecklistPresentationRequest = {
          action: this.action,
          observation: { kind: 'Retained' },
          mode: ChecklistPresentationMode.Activity,
        }
        return this.present(resumed)
      }
    }
  }

  private present(request: ChecklistPresentationRequest): Promise<void> {
    const { action, observation, mode } = request
    return Effect.runPromise(
      this.project(observation).pipe(
        Effect.map((presentation) => {
          const delivery: ChecklistPresentationDelivery = {
            action,
            presentation,
            mode,
          }
          this.acceptPresentation(delivery)
        }),
        Effect.catch(() => Effect.sync(this.invalidated.bind(this, action))),
      ),
    )
  }

  activity(activity: AuthenticationLoginChecklistActivity): Promise<void> {
    this.initialReady = false
    switch (this.ownership(this.action)) {
      case ChecklistOwnership.Replaced:
        return Promise.resolve()
      case ChecklistOwnership.Disposed:
        this.invalidated(this.action)
        return Promise.resolve()
      case ChecklistOwnership.Current:
        break
    }
    this.action.cancel()
    const action = LoginChecklistAction.fresh()
    this.action = action
    const observation: AuthenticationLoginChecklistObservation = {
      kind: 'Activity',
      activity,
    }
    return Effect.runPromise(
      this.project(observation).pipe(
        Effect.map((presentation) => {
          const delivery: ChecklistPresentationDelivery = {
            action,
            presentation,
            mode: ChecklistPresentationMode.Activity,
          }
          this.acceptPresentation(delivery)
        }),
        Effect.catch(() => Effect.sync(this.invalidated.bind(this, action))),
      ),
    )
  }

  cancel(): void {
    switch (this.lifecycle) {
      case ChecklistMountLifecycle.Mounted:
        this.rendering.unavailable()
        break
      case ChecklistMountLifecycle.Disposed:
        break
    }
    this.lifecycle = ChecklistMountLifecycle.Disposed
    this.action.cancel()
  }

  controlOwnership(control: HTMLButtonElement): ChecklistOwnership {
    switch (this.mount.control === control) {
      case true:
        return this.ownership(this.action)
      case false:
        return ChecklistOwnership.Replaced
    }
  }

  private invalidated(action: LoginChecklistAction): void {
    switch (action.lifecycle) {
      case ChecklistActionLifecycle.Cancelled:
        return
      case ChecklistActionLifecycle.Active:
        break
    }
    switch (this.action === action) {
      case false:
        action.cancel()
        return
      case true:
        break
    }
    action.cancel()
    this.rendering.unavailable()
  }

  private ownership(action: LoginChecklistAction): ChecklistOwnership {
    switch (this.action === action) {
      case false:
        return ChecklistOwnership.Replaced
      case true:
        break
    }
    switch (this.lifecycle) {
      case ChecklistMountLifecycle.Disposed:
        return ChecklistOwnership.Disposed
      case ChecklistMountLifecycle.Mounted:
        break
    }
    switch (action.watchLifecycle) {
      case ChecklistActionLifecycle.Cancelled:
        return ChecklistOwnership.Disposed
      case ChecklistActionLifecycle.Active:
        break
    }
    // Original form and pathname are observations; the live mount owns cancellation.
    switch (
      this.mount.control.isConnected &&
      this.mount.surface.body.isConnected &&
      this.mount.surface.body.contains(this.mount.control) &&
      this.mount.control.ownerDocument === document
    ) {
      case true:
        return ChecklistOwnership.Current
      case false:
        return ChecklistOwnership.Disposed
    }
  }

  private acceptPresentation(delivery: ChecklistPresentationDelivery): void {
    const { action, presentation, mode } = delivery
    switch (this.ownership(action)) {
      case ChecklistOwnership.Replaced:
        return
      case ChecklistOwnership.Disposed:
        this.invalidated(action)
        return
      case ChecklistOwnership.Current:
        break
    }
    this.state = presentation.state
    this.initialReady =
      mode === ChecklistPresentationMode.Initial &&
      presentation.outcome_polling === 'Stop' &&
      this.state.kind === 'Activity' &&
      this.state.activity === 'Ready'
    this.remember(action)
    switch (mode) {
      case ChecklistPresentationMode.Initial:
        this.rendering.render(presentation)
        break
      case ChecklistPresentationMode.Activity:
        this.rendering.renderStatus(presentation)
        this.showSiteMessage(presentation)
        break
    }
    switch (presentation.outcome_polling) {
      case 'Stop':
        action.stop()
        break
      case 'Wait':
        action.watch(this.evaluate.bind(this, action))
        break
    }
  }

  /** Saves the attempt once submitted; a new attempt clears the old one. */
  private remember(action: LoginChecklistAction): void {
    const state = this.state
    const remembered = JSON.stringify(state)
    if (remembered === this.remembered) return
    this.remembered = remembered
    if (state.kind === 'Activity' && state.activity === 'Ready') return
    const keep =
      state.kind === 'Outcome' ||
      (state.kind === 'Activity' && state.activity === 'Submitted')
    const message: PilotAttemptMessage = keep
      ? {
          type: PilotAttemptMessageType.Save,
          attempt: {
            state,
            authPath: action.context.authPath,
            startedAt: action.context.startedAt,
          },
        }
      : { type: PilotAttemptMessageType.Clear }
    void sendPilotAttempt(message)
  }

  private showSiteMessage(
    presentation: AuthenticationLoginChecklistPresentation,
  ): void {
    this.rendering.showSiteMessage(
      presentation.status === 'Attention'
        ? authenticationOutcomeObservation.siteErrorMessage(this.mount.workflow)
        : '',
    )
  }

  private project(observation: AuthenticationLoginChecklistObservation) {
    const request: LoginChecklistProjectionRequest = {
      browser: globalThis,
      message: {
        type: CompanionWasmSessionMessageType.ProjectAuthenticationLoginChecklist,
        origin: location.origin,
        payload: { state: this.state, observation },
      },
    }
    return Effect.tryPromise(
      sendLoginChecklistProjection.bind(globalThis, request),
    ).pipe(
      Effect.flatMap((delivery) => {
        switch (delivery.kind) {
          case CompanionWasmRuntimeDeliveryKind.Delivered:
            return Effect.succeed(delivery.response)
          case CompanionWasmRuntimeDeliveryKind.Unavailable: {
            const context: ConstructorParameters<
              typeof ChecklistProjectionFailure
            >[0] = {
              operation:
                CompanionWasmSessionMessageType.ProjectAuthenticationLoginChecklist,
            }
            return Effect.fail(new ChecklistProjectionFailure(context))
          }
        }
      }),
    )
  }

  private evaluate(action: LoginChecklistAction): void {
    switch (this.ownership(action)) {
      case ChecklistOwnership.Replaced:
        return
      case ChecklistOwnership.Disposed:
        this.invalidated(action)
        return
      case ChecklistOwnership.Current:
        break
    }
    switch (action.evaluation) {
      case ChecklistEvaluation.Running:
      case ChecklistEvaluation.Recheck:
        action.evaluation = ChecklistEvaluation.Recheck
        return
      case ChecklistEvaluation.Idle:
        break
    }
    const request: Parameters<
      typeof authenticationOutcomeObservation.collectWorkflowOutcomeObservation
    >[0] = {
      context: action.context,
      workflow: this.mount.workflow,
    }
    const observation =
      authenticationOutcomeObservation.collectWorkflowOutcomeObservation(
        request,
      )
    // Compare raw DOM facts before Rust normalizes the navigation field.
    // A prior Waiting presentation can stand only until the evidence deadline.
    const { elapsedMs, ...observed } = observation
    const facts: ChecklistPageFacts = {
      ...observed,
      pathname: location.pathname,
    }
    const evidence = JSON.stringify(facts)
    if (
      elapsedMs < OUTCOME_EVIDENCE_TIMEOUT_MS &&
      action.waitingEvidence === evidence
    )
      return
    action.evaluation = ChecklistEvaluation.Running
    const sample: ChecklistOutcomeSample = { action, observation, evidence }
    Effect.runFork(this.evaluateEffect(sample))
  }

  private evaluateEffect({
    action,
    observation,
    evidence,
  }: ChecklistOutcomeSample) {
    const execution: ChecklistExecution = { self: this }
    return Effect.gen(execution, function* () {
      const classified = yield* Effect.tryPromise(
        authenticationOutcomeObservation.classifyOutcomeEvidence.bind(
          authenticationOutcomeObservation,
          observation,
        ),
      )
      switch (this.ownership(action)) {
        case ChecklistOwnership.Replaced:
          return
        case ChecklistOwnership.Disposed:
          this.invalidated(action)
          return
        case ChecklistOwnership.Current:
          break
      }
      switch (classified.kind) {
        case AuthenticationOutcomeReadKind.Unavailable:
          this.invalidated(action)
          return
        case AuthenticationOutcomeReadKind.Available:
          break
      }
      const input: AuthenticationLoginChecklistObservation = {
        kind: 'Outcome',
        verdict: classified.verdict.verdict,
        observation,
      }
      const presentation = yield* this.project(input)
      switch (this.ownership(action)) {
        case ChecklistOwnership.Replaced:
          return
        case ChecklistOwnership.Disposed:
          this.invalidated(action)
          return
        case ChecklistOwnership.Current:
          break
      }
      this.state = presentation.state
      this.remember(action)
      this.rendering.renderStatus(presentation)
      this.showSiteMessage(presentation)
      switch (presentation.outcome_polling) {
        case 'Stop':
          action.stop()
          break
        case 'Wait':
          if (
            presentation.state.kind === 'Outcome' &&
            presentation.state.result === 'Waiting'
          )
            action.waitingEvidence = evidence
          break
      }
    }).pipe(
      Effect.catch(() => Effect.sync(this.invalidated.bind(this, action))),
      Effect.ensuring(
        Effect.sync(() =>
          action.finishEvaluation(this.evaluate.bind(this, action)),
        ),
      ),
    )
  }
}

export enum LoginChecklistControlKind {
  Owned = 'owned',
  Unowned = 'unowned',
}
export type LoginChecklistControl =
  | { kind: LoginChecklistControlKind.Owned; progress: LoginChecklistProgress }
  | { kind: LoginChecklistControlKind.Unowned }

type LoginChecklistControlRequest = {
  mount: LoginChecklistMountState
  control: HTMLButtonElement
}
export function loginChecklistForControl(
  request: LoginChecklistControlRequest,
): LoginChecklistControl {
  switch (request.mount.kind) {
    case LoginChecklistMountKind.Unmounted:
      return { kind: LoginChecklistControlKind.Unowned }
    case LoginChecklistMountKind.Mounted:
      switch (request.mount.progress.controlOwnership(request.control)) {
        case ChecklistOwnership.Current:
          return {
            kind: LoginChecklistControlKind.Owned,
            progress: request.mount.progress,
          }
        case ChecklistOwnership.Disposed:
        case ChecklistOwnership.Replaced:
          return { kind: LoginChecklistControlKind.Unowned }
      }
  }
}
