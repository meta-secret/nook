import type { AuthenticationAuthenticatorSetupBatch } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { IdlePasskeyLabels } from './idle-passkey-labels'
import { type AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  passwordFieldDiscovery,
  passkeyControlSelector,
} from '../../../../nook-web-shared/src/extension/password-form-fields'
import {
  CompanionWasmSessionMessageType,
  CompanionWasmLabelKind,
  type CompanionWasmRuntimeMessage,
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
  private readonly addedMedia = new Set<Element>()
  private readonly labels = new IdlePasskeyLabels()
  private readonly controls = new Set<Element>()
  private readonly media = new Set<Element>()
  private readonly headings = new Set<HTMLElement>()
  private readonly visibility = new Set<Element>()
  private readonly dialogs = new Set<HTMLElement>()
  private timer: number | undefined
  private due = 0

  constructor(private readonly wake: () => void) {}

  reset(): void {
    if (this.timer !== undefined) window.clearTimeout(this.timer)
    this.timer = undefined
    this.visibility.clear()
    this.dialogs.clear()
    this.headings.clear()
    this.controls.clear()
    this.media.clear()
    this.addedMedia.clear()
    this.labels.invalidate()
  }

  observe(records: AuthenticationMutationBatch): void {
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
      if (
        [
          'aria-labelledby',
          'role',
          'href',
          'type',
          'data-nook-passkey-control',
        ].includes(attribute)
      )
        this.labels.invalidate()
      if (record.type === 'childList') {
        for (const node of [...record.addedNodes, ...record.removedNodes]) {
          if (node instanceof Element) this.labels.structureChanged(node)
        }
      }
      if (record.type !== 'attributes' || attribute === 'id')
        for (const control of this.labels.affected(record))
          controls.add(control)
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
    if (this.timer === undefined) this.due = now + 1000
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
    this.timer = undefined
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
        instruction.trim() &&
        manual.visibleInstructionCopies.length <
          AuthenticatorEnrollmentSourceBound.MaxPictures
      )
        manual.visibleInstructionCopies.push(instruction)
    }
    this.dialogs.clear()
    this.probeSetup(manual)
    if (this.headings.size) {
      void recoveryCopyObservation
        .idleInstructionsHaveHint(this.headings)
        .then(this.wakeIfPresent)
      this.headings.clear()
    }
    if (this.controls.size) this.probePasskeys(this.controls)
    if (this.media.size) this.probeMedia(this.media)
    this.controls.clear()
    this.media.clear()
  }

  private readonly wakeIfPresent = (present: boolean): void => {
    if (present) this.wake()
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

  private probePasskeys(controls: ControlSet): void {
    const values = new Set<string>()
    for (const control of controls) {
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
      if (label) values.add(label)
    }
    if (!values.size) return
    const message: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.ClassifyPageInputs,
      origin: location.origin,
      payload: {
        fields: [],
        labels: [...values].map((value) => ({
          kind: CompanionWasmLabelKind.PasskeyControl,
          value,
        })),
      },
    }
    void sendCompanionWasmRuntimeMessage(globalThis, message).then(
      (delivery) => {
        if (delivery.kind !== CompanionWasmRuntimeDeliveryKind.Delivered) return
        const result = delivery.response
        if (
          result &&
          typeof result === 'object' &&
          'labels' in result &&
          result.labels.some((label) => label.matches)
        )
          this.wake()
      },
    )
  }

  private probeMedia(media: ControlSet): void {
    const copies = new Set<string>()
    for (const element of media) {
      if (!element.isConnected) continue
      const copy = pageQrCapture.idleMediaInstructionCopy(element)
      if (copy === undefined) continue
      if (this.addedMedia.size < AuthenticatorEnrollmentSourceBound.MaxPictures)
        this.addedMedia.add(element)
      if (copy.trim()) copies.add(copy)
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
    void sendCompanionWasmRuntimeMessage(globalThis, message).then(
      (delivery) => {
        if (delivery.kind !== CompanionWasmRuntimeDeliveryKind.Delivered) return
        const result = delivery.response
        if (
          result &&
          typeof result === 'object' &&
          'authenticatorSetupObservation' in result &&
          result.authenticatorSetupObservation === 'present'
        )
          this.wake()
      },
    )
  }
}
