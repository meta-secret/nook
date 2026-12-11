/* eslint-disable nook-typed-api/no-raw-object-arguments -- Candidate observations are assembled into a Rust-generated request at this adapter boundary. */
import {
  authentication_recovery_copy_evidence,
  type AuthenticationRecoveryCopyEvidence,
} from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import {
  CompanionWasmSessionMessageType,
  CompanionWasmBackupCodeExtractionDecoder,
  type CompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import { Effect, Schema } from 'effect'
import { AuthenticationObservationPurpose } from './authentication-observation-purpose'
import {
  CompanionWasmRuntimeDeliveryKind,
  sendCompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-transport'

import { authenticationSubmissionControls } from '../../../nook-web-shared/src/extension/password-form-submission-controls'

const MAX_RECOVERY_SOURCE_TEXT_UNITS = 256

const MAX_RECOVERY_COPY_ELEMENTS = 128

type RecoveryCopyTexts = string[]

type RecoveryCopyEvidence = AuthenticationRecoveryCopyEvidence

const recoveryEvidenceDecoder: Schema.Codec<RecoveryCopyEvidence> =
  Schema.Struct({
    copy: Schema.String,
    hint: Schema.Literals(['present', 'absent']),
  })

const isRecoveryEvidence = Schema.is(recoveryEvidenceDecoder)

enum RecoveryCopyCollectionScope {
  Instructions = 'instructions',
  ApprovedExcerpt = 'approved-excerpt',
}

type RecoveryCopyCollectionRequest = {
  scope: RecoveryCopyCollectionScope
  elements?: Iterable<HTMLElement>
}

export const recoveryInstructionSelector =
  'h1,h2,h3,h4,h5,h6,[role="heading"],label,legend'

const recoverySecretElementSelector =
  'p, code, pre, kbd, samp, li, [role="listitem"], input, textarea, select, button, [role="textbox"], [contenteditable], [hidden], [aria-hidden="true"], [data-nook-backup-codes], [data-nook-backup-code], [data-secret], [data-setup-key]'

export type DocumentBackupCodeCandidates = string[]

/** Owns this browser host’s resources and interaction lifecycle. */
class RecoveryCopyObservation {
  private evidence: RecoveryCopyEvidence = { copy: '', hint: 'absent' }
  private preparedEmptyInstructions = false
  private readonly hiddenInstructions = new Set<WeakRef<HTMLElement>>()
  private hiddenReference = new WeakMap<HTMLElement, WeakRef<HTMLElement>>()
  private previousInstructions: WeakRef<HTMLElement>[] = []

  /** Visibility-only changes cannot turn already classified visible copy into a hint. */
  hiddenIn(root: Element): HTMLElement[] {
    const revealed: HTMLElement[] = []
    for (const reference of this.hiddenInstructions) {
      const element = reference.deref()
      if (!element?.isConnected) this.hiddenInstructions.delete(reference)
      else if (root.contains(element)) revealed.push(element)
    }
    return revealed
  }

  constructor(private readonly browser: typeof globalThis) {}

  private isVisibleRecoveryCopy(element: HTMLElement): boolean {
    if (!authenticationSubmissionControls.isRenderedControl(element))
      return false
    let current = element
    while (true) {
      if (current.getAttribute('aria-hidden') === 'true') return false
      const parent = current.parentElement
      if (!parent) break
      current = parent
    }
    return true
  }

  private recoveryTexts({
    scope,
    elements: changed,
  }: RecoveryCopyCollectionRequest): RecoveryCopyTexts {
    const texts: RecoveryCopyTexts = []
    const instructions = scope === RecoveryCopyCollectionScope.Instructions
    if (instructions && !changed) {
      this.previousInstructions = []
      this.hiddenInstructions.clear()
      this.hiddenReference = new WeakMap()
    }

    const selector =
      scope === RecoveryCopyCollectionScope.Instructions
        ? recoveryInstructionSelector
        : 'h1, h2, h3, h4, h5, h6, [role="heading"], p, label, legend, button, li, code, pre'
    const elements =
      changed || this.browser.document.querySelectorAll<HTMLElement>(selector)
    for (const element of elements) {
      if (texts.length >= MAX_RECOVERY_COPY_ELEMENTS) break
      if (!element.isConnected || (changed && !element.matches(selector)))
        continue
      if (!this.isVisibleRecoveryCopy(element)) {
        if (
          instructions &&
          !this.hiddenReference.has(element) &&
          this.hiddenInstructions.size < MAX_RECOVERY_COPY_ELEMENTS
        ) {
          const reference = new WeakRef(element)
          this.hiddenReference.set(element, reference)
          this.hiddenInstructions.add(reference)
        }
        continue
      }

      if (
        scope === RecoveryCopyCollectionScope.Instructions &&
        (element.closest(recoverySecretElementSelector) ||
          element.querySelector(recoverySecretElementSelector))
      )
        continue
      if (instructions) {
        const hidden = this.hiddenReference.get(element)
        if (hidden) this.hiddenInstructions.delete(hidden)
        this.hiddenReference.delete(element)
      }
      const text = ((v) => (v ? v : ''))(element.textContent)
      if (text.length > MAX_RECOVERY_SOURCE_TEXT_UNITS) continue
      texts.push(text)
      if (instructions && !changed)
        this.previousInstructions.push(new WeakRef(element))
    }
    return texts
  }

  /** A wake only. The scan publishes independently collected page evidence. */
  async idleInstructionsHaveHint(
    elements: Iterable<HTMLElement>,
  ): Promise<boolean> {
    const collection: RecoveryCopyCollectionRequest = {
      elements,
      scope: RecoveryCopyCollectionScope.Instructions,
    }
    // Keep contextual headings and candidate-bearing headings together, even
    // if they arrived in different mutation batches. Retain DOM references
    // only and apply the pre-consent filter again before each read.
    const changed = new Set(elements)
    for (const reference of this.previousInstructions) {
      const earlier = reference.deref()
      if (earlier?.isConnected && changed.size < MAX_RECOVERY_COPY_ELEMENTS)
        changed.add(earlier)
    }
    collection.elements = changed
    const texts = this.recoveryTexts(collection)
    this.previousInstructions = [...changed]
      .filter((element) => element.isConnected)
      .slice(0, MAX_RECOVERY_COPY_ELEMENTS)
      .map((element) => new WeakRef(element))
    if (!texts.length) return false

    const message: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.AuthenticationRecoveryCopyEvidence,
      payload: { texts },
      origin: this.browser.location.origin,
    }
    const delivery = await sendCompanionWasmRuntimeMessage(
      this.browser,
      message,
    )
    return (
      delivery.kind === CompanionWasmRuntimeDeliveryKind.Delivered &&
      isRecoveryEvidence(delivery.response) &&
      delivery.response.hint === 'present'
    )
  }

  async prepareAuthenticationRecoveryEvidence(
    purpose = AuthenticationObservationPurpose.Fresh,
  ): Promise<void> {
    const collection: RecoveryCopyCollectionRequest = {
      scope: RecoveryCopyCollectionScope.Instructions,
    }
    const texts = this.recoveryTexts(collection)
    // The initial UI default is not a projection. Reuse only an empty
    // instruction list that the companion has already classified.
    switch (
      purpose === AuthenticationObservationPurpose.PassiveScan &&
      texts.length === 0 &&
      this.preparedEmptyInstructions
    ) {
      case true:
        return
      case false:
        this.preparedEmptyInstructions = false
    }
    const delivery = await sendCompanionWasmRuntimeMessage(this.browser, {
      type: CompanionWasmSessionMessageType.AuthenticationRecoveryCopyEvidence,
      payload: { texts },
      origin: this.browser.location.origin,
    })
    switch (true) {
      case delivery.kind === CompanionWasmRuntimeDeliveryKind.Delivered &&
        isRecoveryEvidence(delivery.response):
        this.evidence = delivery.response
        this.preparedEmptyInstructions = texts.length === 0
        return
      case true:
        throw new Error('Recovery instruction observation runtime unavailable.')
    }
  }

  private currentEvidence(): RecoveryCopyEvidence {
    if (typeof chrome === 'object' && Boolean(chrome.runtime?.id)) {
      return this.evidence
    }
    const collection: RecoveryCopyCollectionRequest = {
      scope: RecoveryCopyCollectionScope.Instructions,
    }
    return authentication_recovery_copy_evidence({
      texts: this.recoveryTexts(collection),
    })
  }

  authenticationRecoveryEvidence(): RecoveryCopyEvidence {
    return this.currentEvidence()
  }

  authenticationRecoveryCopy(): string {
    return this.authenticationRecoveryEvidence().copy
  }

  recoveryCopyHasBackupCodeHint(recoveryCopy: string): boolean {
    const evidence = this.currentEvidence()
    return recoveryCopy === evidence.copy && evidence.hint === 'present'
  }

  pageHasDocumentBackupCodeHint(): boolean {
    return this.currentEvidence().hint === 'present'
  }

  extractDocumentBackupCodeCandidates(sourceText?: string): Promise<string[]> {
    const browser = this.browser
    const collection: RecoveryCopyCollectionRequest = {
      scope: RecoveryCopyCollectionScope.ApprovedExcerpt,
    }
    const request: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.ExtractAuthenticationBackupCodeCandidates,
      origin: this.browser.location.origin,
      payload: {
        text: ((...[text = this.recoveryTexts(collection).join('\n')]) => text)(
          sourceText,
        ),
      },
    }
    return Effect.runPromise(
      Effect.gen(function* () {
        const delivery = yield* Effect.tryPromise(() =>
          sendCompanionWasmRuntimeMessage(browser, request),
        )
        if (delivery.kind !== CompanionWasmRuntimeDeliveryKind.Delivered)
          return yield* Effect.fail(
            new Error('Backup code extraction runtime unavailable.'),
          )
        const result = yield* Schema.decodeUnknownEffect(
          CompanionWasmBackupCodeExtractionDecoder,
        )(delivery.response)
        return result.codes
      }),
    )
  }

  clearBackupCodeCandidates(codes: DocumentBackupCodeCandidates): void {
    for (let index = 0; index < codes.length; index += 1) {
      codes[index] = ''
    }
  }
}

export const recoveryCopyObservation = new RecoveryCopyObservation(globalThis)
