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

/** Serializes one offer's evidence reads and discards superseded replies. */
export class PendingSaveEvidenceMonitor {
  private running = false
  private waitingForFormChange = false
  private dirty = false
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

  waitForFormChange(): void {
    this.waitingForFormChange = this.watch.sensor.submittedFormStillVisible()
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
    this.dirty ||=
      this.running ||
      records.some((record) =>
        this.watch.sensor.request.submittedNodes.some((field) =>
          record.type === 'attributes'
            ? record.target.contains(field)
            : [...record.removedNodes].some((node) => node.contains(field)),
        ),
      )
  }

  get current(): boolean {
    if (!this.attached) return false
    const records = this.watch.observer?.takeRecords()
    if (records?.length) this.changed(records)
    return (
      !this.dirty &&
      this.href === location.href &&
      Date.now() < this.transportDeadline
    )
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
      if (!this.running) poll()
    }, OUTCOME_EVIDENCE_POLL_MS)
    poll()
  }

  async run(
    evaluate: (monitor: PendingSaveEvidenceMonitor) => Promise<void>,
  ): Promise<void> {
    if (!this.attached || this.running) return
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
      this.dirty = false
      this.href = location.href
      await evaluate(this)
    } catch {
      if (this.attached) this.request.fail()
    } finally {
      this.running = false
      if (this.attached) {
        if (finalObservation || Date.now() >= this.transportDeadline)
          this.request.fail()
        else if (!this.current) this.request.poll()
      }
    }
  }
}
