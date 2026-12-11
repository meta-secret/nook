import { Effect, Schema } from 'effect'
import type {
  AuthenticationAuthenticatorSetupBatch,
  IdleAuthenticationTextDependencies,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { IdlePasskeyLabels } from './idle-passkey-labels'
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
type MediaInstructionMutation = { media: Element; target: Element }
const mediaSelector = 'img,svg,canvas'
const dialogSelector =
  'dialog,[role="dialog"],[role="alertdialog"],[aria-modal="true"]'
const scopeSelector = dialogSelector + ',section,article,form,[role="group"]'
const elementsOfInterest = [
  passkeyControlSelector,
  recoveryInstructionSelector,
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
  private readonly interest = new IdleTextInterestFilter()
  private readonly delivery: IdleEvidenceDelivery
  private readonly addedMedia = new Set<Element>()
  private labels: IdlePasskeyLabels | false = false
  private readonly controls = new Set<Element>()
  private readonly media = new Set<Element>()
  private readonly headings = new Set<HTMLElement>()
  private readonly visibility = new Set<Element>()
  private readonly dialogs = new Set<HTMLElement>()
  private timer: number | false = false
  private due = 0

  constructor(private readonly wake: () => void) {
    this.delivery = new IdleEvidenceDelivery(wake)
  }

  reset(): void {
    if (this.timer !== false) window.clearTimeout(this.timer)
    this.timer = false
    this.visibility.clear()
    this.dialogs.clear()
    this.headings.clear()
    this.controls.clear()
    this.media.clear()
    this.addedMedia.clear()
    this.delivery.retire()
    this.labels = false
  }

  observe(records: AuthenticationMutationBatch): void {
    const labels = (this.labels ||= new IdlePasskeyLabels())
    labels.synchronize(records)
    const { controls, media, headings } = this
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
      if (record.type !== 'attributes' || attribute === 'id')
        for (const control of labels.affected(record)) controls.add(control)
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
      if (record.type === 'childList') {
        for (const node of record.addedNodes) {
          if (!(node instanceof Element)) continue

          collect(node)
          if (node.childElementCount) {
            for (const child of node.querySelectorAll(elementsOfInterest))
              collect(child)
          }
        }
      }
      if (record.type !== 'attributes' || visibilityAttributes.has(attribute)) {
        this.includeNearbyMedia(target)
      }
    }
    if (
      !headings.size &&
      !controls.size &&
      !media.size &&
      !this.visibility.size &&
      !this.dialogs.size
    )
      return
    // Ambiguous copy may change at animation speed. Coalesce trailing changes
    // while guaranteeing a probe within one second even on a streaming feed.
    const now = performance.now()
    if (this.timer === false) this.due = now + 1000
    else window.clearTimeout(this.timer)

    this.timer = window.setTimeout(
      () => this.probe(),
      Math.max(0, Math.min(250, this.due - now)),
    )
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
    this.timer = false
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
