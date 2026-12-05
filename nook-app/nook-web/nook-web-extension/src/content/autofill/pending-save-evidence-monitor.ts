import {
  SavePageWatchKind,
  saveOfferState,
  type PendingSaveWatch,
} from './state'
import {
  OUTCOME_EVIDENCE_POLL_MS,
  OUTCOME_EVIDENCE_TIMEOUT_MS,
} from './workflow-ui'

type PendingSaveMonitorRequest = {
  watch: PendingSaveWatch
  poll: () => void
  fail: () => void
}

enum InvalidatedEvidence {
  None = 'none',
  Page = 'page',
  SubmittedForm = 'submitted-form',
}

enum EvidenceRetry {
  Available = 'available',
  Trailing = 'trailing',
  Deferred = 'deferred',
}

/** Serializes one offer's evidence reads and discards superseded replies. */
export class PendingSaveEvidenceMonitor {
  private running = false
  private waitingForFormChange = false
  private invalidation = InvalidatedEvidence.None
  private retry = EvidenceRetry.Available
  private href = location.href
  private readonly deadline: number
  private readonly transportDeadline: number

  constructor(private readonly request: PendingSaveMonitorRequest) {
    const now = Date.now()
    this.deadline =
      Math.min(now, request.watch.startedAt) + OUTCOME_EVIDENCE_TIMEOUT_MS
    // Rust still gets a final observation at its timeout. Bound the wait for
    // an unresponsive transport even when the offer arrived after that time.
    this.transportDeadline =
      Math.max(now, this.deadline) + OUTCOME_EVIDENCE_TIMEOUT_MS
  }

  get watch(): PendingSaveWatch {
    return this.request.watch
  }

  // Only Rust Waiting can survive an unrelated page mutation. A decision
  // that shows or dismisses an offer always needs strictly current evidence.
  get canConfirmWaiting(): boolean {
    return (
      this.live &&
      this.invalidation !== InvalidatedEvidence.SubmittedForm &&
      this.watch.sensor.submittedFormStillVisible()
    )
  }

  waitForFormChange(): void {
    if (!this.canConfirmWaiting) return
    this.waitingForFormChange = true
    this.invalidation = InvalidatedEvidence.None
  }

  private observeRestoration(): void {
    if (this.watch.sensor.observeSubmittedRestoration())
      this.invalidation = InvalidatedEvidence.SubmittedForm
  }

  private get attached(): boolean {
    const current = saveOfferState.watch
    return (
      current.kind === SavePageWatchKind.Watching &&
      current.watch === this.request.watch
    )
  }

  private changed(records: readonly MutationRecord[]): void {
    // Text edits invalidate a pending read, but only the original attributes
    // and child-list signals count as a submission transition.
    if (records.some((record) => record.type !== 'characterData')) {
      this.watch.sawMutation = true
      this.watch.sensor.sawMutation = true
    }
    this.observeRestoration()
    if (this.invalidation === InvalidatedEvidence.SubmittedForm) return
    if (
      records.some((record) =>
        this.watch.sensor.request.submittedNodes.some((field) =>
          record.type === 'attributes'
            ? record.target.contains(field)
            : [...record.removedNodes].some((node) => node.contains(field)),
        ),
      )
    )
      this.invalidation = InvalidatedEvidence.SubmittedForm
    else if (this.running) this.invalidation = InvalidatedEvidence.Page
  }

  get current(): boolean {
    return this.live && this.invalidation === InvalidatedEvidence.None
  }

  private get live(): boolean {
    if (!this.attached) return false
    this.observeRestoration()
    const records = this.watch.observer?.takeRecords()
    if (records?.length) this.changed(records)
    return this.href === location.href && Date.now() < this.transportDeadline
  }

  start(): void {
    const { watch, poll, fail } = this.request
    watch.observer = new MutationObserver((records) => {
      if (!this.attached) return
      this.changed(records)
      if (!this.running) poll()
    })
    const options: MutationObserverInit = {
      childList: true,
      subtree: true,
      attributes: true,
      characterData: true,
    }
    watch.observer.observe(document.documentElement, options)
    watch.timer = window.setInterval(() => {
      if (!this.attached) return
      if (Date.now() >= this.transportDeadline) return fail()
      this.retry = EvidenceRetry.Available
      if (this.running) this.observeRestoration()
      else poll()
    }, OUTCOME_EVIDENCE_POLL_MS)
    poll()
  }

  async run(
    evaluate: (monitor: PendingSaveEvidenceMonitor) => Promise<void>,
  ): Promise<void> {
    if (!this.attached || this.running || this.retry === EvidenceRetry.Deferred)
      return
    const finalObservation = Date.now() >= this.deadline
    this.running = true
    try {
      // A Rust Waiting observation with the original form present already
      // reset the absence clock. Still recheck CSS, errors and URL on polls.
      if (
        this.waitingForFormChange &&
        !finalObservation &&
        this.current &&
        this.watch.sensor.submittedFormStillVisible()
      )
        return
      this.waitingForFormChange = false
      this.invalidation = InvalidatedEvidence.None
      this.href = location.href
      await evaluate(this)
    } catch {
      if (this.attached) this.request.fail()
    } finally {
      this.running = false
      if (this.attached) {
        if (finalObservation || Date.now() >= this.transportDeadline)
          this.request.fail()
        else if (!this.current) {
          // One immediate trailing pass per poll. A still-busy page yields
          // to the elapsed-time monitor instead of chaining IPC indefinitely.
          if (this.retry === EvidenceRetry.Available) {
            this.retry = EvidenceRetry.Trailing
            this.request.poll()
          } else this.retry = EvidenceRetry.Deferred
        }
      }
    }
  }
}
