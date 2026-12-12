import { Effect, Schema } from 'effect'
import type {
  AuthenticationAuthenticatorSetupBatch,
  IdleAuthenticationTextDependencies,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { IdlePasskeyLabels } from './idle-passkey-labels'
import { OwnedDeadline } from '../../../../nook-web-shared/src/vault-app/lib/runtime/owned-deadline'
import { type AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  passwordFieldDiscovery,
  passkeyControlSelector,
} from '../../../../nook-web-shared/src/extension/password-form-fields'
import {
  CompanionWasmAuthenticatorSetupResponseDecoder,
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
  type CompanionWasmSessionResponse,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  sendCompanionWasmRuntimeMessage,
  CompanionWasmRuntimeDeliveryKind,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-transport'
import {
  recoveryInstructionSelector,
  recoveryCopyObservation,
} from '../../lib/backup-code-candidates'
import { pageQrCapture } from '../../lib/page-qr-capture'
import { AuthenticatorEnrollmentSourceBound } from '../../../../nook-web-shared/src/extension/authenticator-enrollment-candidates'

declare const __NOOK_IDLE_TEXT_DEPENDENCIES__: IdleAuthenticationTextDependencies

enum IdleTextInterest {
  Unrelated = 'unrelated',
  Candidate = 'candidate',
}

/** Only necessary substrings, supplied by the Rust classifier at build time.
 * A hit never identifies a control. Rust still checks phrases, word boundaries,
 * negative copy, and the relationship between instructions and candidates. */
class IdleTextInterestFilter {
  private static readonly MAX_LOCAL_UNITS = 256
  private static readonly LABEL_ATTRIBUTES = ['aria-label', 'title', 'alt']
  private readonly dependencies = __NOOK_IDLE_TEXT_DEPENDENCIES__
  private readonly passkeyPhrases = this.dependencies.passkey_labels.map(
    (label) => label.replaceAll(' ', ''),
  )

  passkey(label: string): IdleTextInterest {
    // Compact the separators consumed by Rust's expand_identity_text, including
    // NEL (Rust whitespace outside JS \s). Implicit breaks at case and digit
    // transitions already leave adjacent text. Disjoint fragments cannot match.
    const compact = label.toLowerCase().replace(/[\s_./#\u0085-]+/gu, '')
    switch (this.passkeyPhrases.some((phrase) => compact.includes(phrase))) {
      case true:
        return IdleTextInterest.Candidate
      case false:
        return IdleTextInterest.Unrelated
    }
  }

  /** Only rule out a complete, small, non-editable leaf. Linked and compound
   * labels stay on the deferred path, with their live DOM dependencies. */
  control(element: Element): IdleTextInterest {
    switch (true) {
      case !(
        element instanceof HTMLButtonElement ||
        element instanceof HTMLAnchorElement
      ):
      case element.hasAttribute('data-nook-passkey-control'):
      case element.hasAttribute('aria-labelledby'):
      case element.hasAttribute('value'):
      case element instanceof HTMLElement && element.isContentEditable:
      case element.childElementCount !== 0:
      case element.childNodes.length > 1:
      case element.firstChild instanceof Text &&
        element.firstChild.length > IdleTextInterestFilter.MAX_LOCAL_UNITS:
        return IdleTextInterest.Candidate
      case true:
        break
    }
    for (const name of IdleTextInterestFilter.LABEL_ATTRIBUTES) {
      const attribute = element.getAttribute(name)
      switch (
        typeof attribute === 'string' &&
        attribute.length > IdleTextInterestFilter.MAX_LOCAL_UNITS
      ) {
        case true:
          return IdleTextInterest.Candidate
        case false:
          continue
      }
    }
    return this.passkey(
      passwordFieldDiscovery.localActivationControlLabel(element),
    )
  }

  recovery(texts: RecoveryInstructions): RecoveryInstructions {
    // A later fragment can complete a previously observed recovery heading.
    // Send the whole bounded, pre-consent-safe group or none of it.
    for (const text of texts) {
      const lower = text.toLowerCase()
      switch (
        this.dependencies.recovery_instructions.some((hint) =>
          lower.includes(hint),
        )
      ) {
        case true:
          return texts
        case false:
          continue
      }
    }
    return []
  }

  setup(copy: string): IdleTextInterest {
    const lower = copy.toLowerCase()
    switch (
      this.dependencies.setup_instructions.some((hint) => lower.includes(hint))
    ) {
      case true:
        return IdleTextInterest.Candidate
      case false:
        return IdleTextInterest.Unrelated
    }
  }
}

type RecoveryInstructions = readonly string[]
type IdleTextWakeFields = {
  readonly requiresScan: Schema.Literal<true>
}
type IdleEvidenceMessage = Extract<
  CompanionWasmRuntimeMessage,
  {
    readonly type:
      | CompanionWasmSessionMessageType.ProbeIdleAuthenticationText
      | CompanionWasmSessionMessageType.AuthenticationAuthenticatorSetupObservation
  }
>

interface IdleEvidenceReply {
  readonly type: IdleEvidenceMessage['type']
  readonly response: CompanionWasmSessionResponse
}

/** One idle observation lifetime. Only the first current positive may wake.
 * Chrome cannot retract a sent message, so retiring a lifetime ignores its replies. */
class IdleEvidenceDelivery {
  private static readonly fields: IdleTextWakeFields = {
    requiresScan: Schema.Literal(true),
  }
  private static readonly textWake = Schema.is(
    Schema.Struct(IdleEvidenceDelivery.fields),
  )
  private static readonly setup = Schema.is(
    CompanionWasmAuthenticatorSetupResponseDecoder,
  )
  private revision = 0

  constructor(private readonly wake: () => void) {}

  retire(): void {
    this.revision++
  }

  private receive({ type, response }: IdleEvidenceReply): void {
    switch (type) {
      case CompanionWasmSessionMessageType.ProbeIdleAuthenticationText:
        switch (IdleEvidenceDelivery.textWake(response)) {
          case false:
            return
          case true:
            break
        }
        break
      case CompanionWasmSessionMessageType.AuthenticationAuthenticatorSetupObservation:
        switch (
          IdleEvidenceDelivery.setup(response) &&
          response.authenticatorSetupObservation === 'present'
        ) {
          case false:
            return
          case true:
            break
        }
        break
    }
    this.retire()
    this.wake()
  }

  send(message: IdleEvidenceMessage): void {
    const revision = this.revision
    const request = Effect.promise(() =>
      sendCompanionWasmRuntimeMessage(globalThis, message),
    )
    void Effect.runPromise(
      request.pipe(
        Effect.map((delivery) => {
          switch (delivery.kind) {
            case CompanionWasmRuntimeDeliveryKind.Unavailable:
              return
            case CompanionWasmRuntimeDeliveryKind.Delivered:
              break
          }
          switch (revision === this.revision) {
            case false:
              return
            case true:
              break
          }
          const reply: IdleEvidenceReply = {
            type: message.type,
            response: delivery.response,
          }
          this.receive(reply)
        }),
      ),
    )
  }
}

type ControlSet = ReadonlySet<Element>

enum SettlementKind {
  Idle = 'idle',
  Pending = 'pending',
}
type Settlement =
  | { readonly kind: SettlementKind.Idle }
  | {
      readonly kind: SettlementKind.Pending
      readonly ceiling: number
      settle: number
    }

/** Repeated edits of the same node count as fresh evidence. A queued target
 * alone cannot extend the deadline on an unrelated delivery. */
enum BatchInterest {
  Unrelated = 'unrelated',
  Changed = 'changed',
}

class EvidenceTargets<T extends Element> extends Set<T> {
  constructor(private readonly changed: () => void) {
    super()
  }
  override add(element: T): this {
    this.changed()
    return super.add(element)
  }
}
type MediaInstructionMutation = { media: Element; target: Element }
const mediaSelector = 'img,svg,canvas'
const dialogSelector =
  'dialog,[role="dialog"],[role="alertdialog"],[aria-modal="true"]'
const scopeSelector = dialogSelector + ',section,article,form,[role="group"]'
const elementsOfInterest = [
  passkeyControlSelector,
  recoveryInstructionSelector,
  // A nested paragraph can supply the instructions for an earlier QR.
  'p',
  mediaSelector,
  dialogSelector,
].join(',')
const controlCopyAttributes = new Set([
  'aria-label',
  'aria-labelledby',
  'title',
  'alt',
  'value',
  'role',
  'href',
  'type',
  'data-nook-passkey-control',
])
const visibilityAttributes = new Set([
  'class',
  'style',
  'hidden',
  'aria-hidden',
  'open',
  'inert',
])

/** Local changes request fresh discovery only after a matching Rust projection.
 * Neither the projection nor its source nodes authorize an action. */
export class IdleAuthenticationEvidence {
  private static readonly QUIET_MS = 250
  private static readonly MAX_WAIT_MS = 1000
  private readonly interest = new IdleTextInterestFilter()
  private readonly delivery: IdleEvidenceDelivery
  private readonly addedMedia = new Set<Element>()
  private labels: IdlePasskeyLabels | false = false
  private batch = BatchInterest.Unrelated
  private readonly noteChange = () => {
    this.batch = BatchInterest.Changed
  }
  private readonly controls = new EvidenceTargets<Element>(this.noteChange)
  private readonly changedControls = new Set<Element>()
  private readonly media = new EvidenceTargets<Element>(this.noteChange)
  private readonly headings = new EvidenceTargets<HTMLElement>(this.noteChange)
  private readonly visibility = new EvidenceTargets<Element>(this.noteChange)
  private readonly dialogs = new EvidenceTargets<HTMLElement>(this.noteChange)
  private readonly deadline = new OwnedDeadline(() => this.settle())
  private timing: Settlement = { kind: SettlementKind.Idle }

  constructor(private readonly wake: () => void) {
    this.delivery = new IdleEvidenceDelivery(wake)
  }

  reset(): void {
    this.deadline.cancel()
    this.timing = { kind: SettlementKind.Idle }
    this.visibility.clear()
    this.dialogs.clear()
    this.headings.clear()
    this.controls.clear()
    this.changedControls.clear()
    this.media.clear()
    this.addedMedia.clear()
    this.delivery.retire()
    this.labels = false
  }

  observe(records: AuthenticationMutationBatch): void {
    this.batch = BatchInterest.Unrelated
    const labels = (this.labels ||= new IdlePasskeyLabels(elementsOfInterest))
    const { changedControls: controls, media, headings } = this
    const collect = (element: Element): void => {
      if (element.matches(passkeyControlSelector)) controls.add(element)
      if (element.matches(mediaSelector)) media.add(element)
      if (element instanceof HTMLElement && element.matches(dialogSelector))
        this.dialogs.add(element)
      if (element.matches('p,h1,h2,h3,h4,h5,h6'))
        this.includeNearbyMedia(element)
      if (
        element instanceof HTMLElement &&
        element.matches(recoveryInstructionSelector)
      )
        headings.add(element)
    }
    const changes = labels.synchronize(records)
    for (const element of changes.inserted) collect(element)
    for (const control of changes.controls) controls.add(control)
    const inspected = new Set<Element>()
    for (const record of records) {
      const target =
        record.target instanceof Element
          ? record.target
          : record.target.parentElement
      if (!target || !target.isConnected) continue
      if (
        record.type === 'attributes' &&
        target.getAttribute(record.attributeName || '') === record.oldValue
      )
        continue
      const attribute = record.attributeName || ''
      // Inserted subtrees and old ID endpoints were handled above. Text and
      // child-list edits on the same target now describe one live context.
      if (record.type !== 'attributes') {
        if (inspected.has(target)) continue
        inspected.add(target)
      }
      const copyChanged =
        record.type !== 'attributes' || controlCopyAttributes.has(attribute)
      if (copyChanged) {
        const control = target.closest(passkeyControlSelector)
        if (control) controls.add(control)
      }
      if (
        record.type !== 'attributes' ||
        visibilityAttributes.has(attribute) ||
        attribute === 'role'
      ) {
        const heading = target.closest(recoveryInstructionSelector)
        if (heading instanceof HTMLElement) headings.add(heading)
      }
      const dialog = target.closest(dialogSelector)
      if (
        dialog instanceof HTMLElement &&
        (record.type !== 'attributes' ||
          visibilityAttributes.has(attribute) ||
          attribute === 'aria-labelledby' ||
          attribute === 'aria-describedby')
      )
        this.dialogs.add(dialog)
      if (record.type === 'attributes' && target.matches(mediaSelector))
        media.add(target)
      if (visibilityAttributes.has(attribute)) this.visibility.add(target)
      if (record.type !== 'attributes' || visibilityAttributes.has(attribute)) {
        this.includeNearbyMedia(target)
      }
    }
    for (const control of controls) {
      switch (this.interest.control(control)) {
        case IdleTextInterest.Unrelated:
          continue
        case IdleTextInterest.Candidate:
          this.controls.add(control)
      }
    }
    controls.clear()
    this.extend()
  }

  private extend(): void {
    switch (this.batch) {
      case BatchInterest.Unrelated:
        return
      case BatchInterest.Changed:
        break
    }
    const now = performance.now()
    const settle = now + IdleAuthenticationEvidence.QUIET_MS
    switch (this.timing.kind) {
      case SettlementKind.Idle:
        this.timing = {
          kind: SettlementKind.Pending,
          ceiling: now + IdleAuthenticationEvidence.MAX_WAIT_MS,
          settle,
        }
        this.deadline.arm(IdleAuthenticationEvidence.QUIET_MS)
        return
      case SettlementKind.Pending:
        this.timing.settle = Math.min(this.timing.ceiling, settle)
    }
  }

  private settle(): void {
    switch (this.timing.kind) {
      case SettlementKind.Idle:
        return
      case SettlementKind.Pending:
        break
    }
    const remaining = this.timing.settle - performance.now()
    switch (remaining > 0) {
      case true:
        return this.deadline.arm(remaining)
      case false:
        this.timing = { kind: SettlementKind.Idle }
        this.probe()
    }
  }

  private includeNearbyMedia(target: Element): void {
    for (const ref of pageQrCapture.lastObservedMedia) {
      const media = ref.deref()
      if (!media?.isConnected) continue
      const mutation: MediaInstructionMutation = { media, target }
      if (this.instructionMayChange(mutation)) this.media.add(media)
    }

    for (const item of this.addedMedia) {
      if (!item.isConnected) this.addedMedia.delete(item)
      else {
        const mutation: MediaInstructionMutation = { media: item, target }
        if (this.instructionMayChange(mutation)) this.media.add(item)
      }
    }
  }

  private probe(): void {
    for (const root of this.visibility) {
      if (!root.isConnected) continue
      for (const hidden of recoveryCopyObservation.hiddenIn(root))
        this.headings.add(hidden)
      if (root.childElementCount) {
        for (const dialog of root.querySelectorAll<HTMLElement>(dialogSelector))
          this.dialogs.add(dialog)
        for (const media of root.querySelectorAll(mediaSelector))
          this.media.add(media)
      }
      if (
        root.matches('[data-nook-passkey-control]') ||
        (root.childElementCount &&
          root.querySelector('[data-nook-passkey-control]')) ||
        (passwordFieldDiscovery.hasClassifiedPasskeyLabels &&
          passwordFieldDiscovery.pageHasPasskeyControl(root))
      ) {
        this.reset()
        this.wake()
        return
      }
    }
    this.visibility.clear()
    const manual: AuthenticationAuthenticatorSetupBatch = {
      visibleInstructionCopies: [],
      qrMedia: 'absent',
    }
    for (const dialog of this.dialogs) {
      if (!dialog.isConnected) continue
      for (const image of dialog.querySelectorAll(mediaSelector))
        this.media.add(image)
      const instruction = pageQrCapture.idleDialogInstructionCopy(dialog)
      if (
        this.interest.setup(instruction) === IdleTextInterest.Candidate &&
        manual.visibleInstructionCopies.length <
          AuthenticatorEnrollmentSourceBound.MaxPictures
      )
        manual.visibleInstructionCopies.push(instruction)
    }
    this.dialogs.clear()
    this.probeSetup(manual)
    if (this.headings.size || this.controls.size) this.probeText()
    this.headings.clear()
    if (this.media.size) this.probeMedia(this.media)
    this.controls.clear()
    this.media.clear()
  }

  private instructionMayChange({
    media,
    target,
  }: MediaInstructionMutation): boolean {
    const scope = media.closest(scopeSelector)
    if (scope)
      return (
        scope.contains(target) &&
        Boolean(target.closest('p,h1,h2,h3,h4,h5,h6') || target === scope)
      )
    // Unscoped QR instructions can be in the preceding branch of a media-only wrapper.
    let branch = media
    while (branch.parentElement) {
      if (
        branch.previousElementSibling?.contains(target) ||
        branch.nextElementSibling?.contains(target) ||
        target === branch.parentElement
      )
        return true
      const parent = branch.parentElement
      if (!parent.matches('span,div') || parent.children.length !== 1) break
      branch = parent
    }
    return false
  }

  private probeText(): void {
    const values = new Set<string>()
    for (const control of this.controls) {
      if (!control.isConnected || !control.matches(passkeyControlSelector))
        continue
      if (control.hasAttribute('data-nook-passkey-control')) {
        this.reset()
        this.wake()
        return
      }
      // A custom ARIA role does not turn an editable value into a button label.
      if (
        control instanceof HTMLInputElement &&
        control.type !== 'button' &&
        control.type !== 'submit'
      )
        continue
      const label = passwordFieldDiscovery.localActivationControlLabel(control)
      switch (this.interest.passkey(label)) {
        case IdleTextInterest.Unrelated:
          continue
        case IdleTextInterest.Candidate:
          values.add(label)
      }
    }
    let recoveryInstructions: RecoveryInstructions = []
    switch (this.headings.size) {
      case 0:
        break
      default:
        recoveryInstructions = this.interest.recovery(
          recoveryCopyObservation.idleInstructionTexts(this.headings),
        )
    }
    if (!values.size && !recoveryInstructions.length) return
    const message: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.ProbeIdleAuthenticationText,
      origin: location.origin,
      payload: { passkeyLabels: [...values], recoveryInstructions },
    }
    this.delivery.send(message)
  }

  private probeMedia(media: ControlSet): void {
    const copies = new Set<string>()
    for (const element of media) {
      if (!element.isConnected) continue
      const copy = pageQrCapture.idleMediaInstructionCopy(element)
      if (copy === false) continue
      if (this.addedMedia.size < AuthenticatorEnrollmentSourceBound.MaxPictures)
        this.addedMedia.add(element)
      switch (this.interest.setup(copy)) {
        case IdleTextInterest.Unrelated:
          continue
        case IdleTextInterest.Candidate:
          copies.add(copy)
      }
    }
    const payload: AuthenticationAuthenticatorSetupBatch = {
      visibleInstructionCopies: [...copies].slice(
        0,
        AuthenticatorEnrollmentSourceBound.MaxPictures,
      ),
      qrMedia: 'present',
    }
    this.probeSetup(payload)
  }

  private probeSetup(payload: AuthenticationAuthenticatorSetupBatch): void {
    if (!payload.visibleInstructionCopies.length) return
    const message: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.AuthenticationAuthenticatorSetupObservation,
      origin: location.origin,
      payload,
    }
    this.delivery.send(message)
  }
}
