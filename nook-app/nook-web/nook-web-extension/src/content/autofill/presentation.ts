import type { AuthenticationDiagnosticObservation } from './authentication-diagnostics'
import type { AuthenticationCheckpointObservation } from './authentication-surface-observation'

export enum PresentationOutcome {
  Inconclusive = 'inconclusive',
  Removed = 'removed',
  Rendered = 'rendered',
  Stale = 'stale',
  Suppressed = 'suppressed',
  Watching = 'watching',
}

/** A single page presentation attempt. Owners must check current after every reply. */
export interface PresentationScope {
  readonly current: () => boolean
  readonly revision: number
  readonly checkpoint: AuthenticationCheckpointObservation
  readonly record: (observation: AuthenticationDiagnosticObservation) => void
  readonly refresh: () => void
}
