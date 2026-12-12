import type { AuthenticationAuthenticatorSetupBatch } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import type { AuthenticationMutationBatch } from '../../../nook-web-shared/src/extension/authentication-fact-attributes'
import { AuthenticatorEnrollmentSourceBound } from '../../../nook-web-shared/src/extension/authenticator-enrollment-candidates'
import { QrMediaKind, type QrMedia } from './qr-media-raster'
import {
  ElementRendering,
  RenderedElementVisibility,
} from './rendered-element-visibility'
import type { SetupKeySource, SetupKeySources } from './setup-key-candidates'

enum InstructionElementCapture {
  Excluded = 'excluded',
  Visible = 'visible',
}

enum InstructionCandidateKind {
  /** Headings, paragraphs, and a dialog's own label or description. */
  Prose = 'prose',
  /** A dialog div or span before the QR that counts only for its own text. */
  TextLeaf = 'text-leaf',
}

type InstructionCandidate = {
  readonly kind: InstructionCandidateKind
  readonly element: HTMLElement
}

/** Instruction candidates in the order their copy reads them. */
type InstructionCandidates = InstructionCandidate[]
type InstructionCandidateMutation = {
  candidate: InstructionCandidate
  targets: ReadonlySet<Node>
}

/** The visible QR media collected for one observation or trusted decode. */
export type VisibleQrMedia = readonly QrMedia[]

/** One dialog's instruction lookup for the QR media it contains. */
type DialogInstructionRequest = {
  readonly dialog: HTMLElement
  readonly media: Element
}

/** One dialog without QR media, read only for its title and headings. */
type DialogHeadingRequest = {
  readonly dialog: HTMLElement
}

/** The dialog attributes whose referenced elements count as its copy. */
type DialogReferenceRequest = {
  readonly dialog: HTMLElement
  readonly attributes: readonly string[]
}

/** One dialog element considered as instruction copy for that media. */
type DialogContentRequest = {
  readonly element: HTMLElement
  readonly media: Element
}

/** A setup scope and the instruction candidates its pre-consent copy reads. */
type SetupScope = {
  readonly element: HTMLElement
  readonly candidates: InstructionCandidate[]
}

interface InstructedDialog {
  readonly scope: SetupScope
  readonly copy: string
}

enum MediaEligibility {
  Excluded = 'excluded',
  Candidate = 'candidate',
}

/** DOM references for a single trusted action. Never saved with the observation. */
interface SetupElements {
  readonly media: VisibleQrMedia
  readonly sources: SetupKeySources
}

/**
 * Locates setup media and bounded, non-secret instructions. Mutation checks
 * use these same candidates but never publish an observation or invoke WASM.
 */
export class PageQrInstructions {
  private static readonly MIN_QR_EDGE_PX = 80
  private static readonly MEDIA_SELECTOR = 'canvas, img, svg'
  private static readonly INSTRUCTION_SCOPE_SELECTOR =
    'section, article, form, [role="group"]'
  /** A modal's own title and body describe the QR it shows. */
  private static readonly DIALOG_SCOPE_SELECTOR =
    'dialog, [role="dialog"], [role="alertdialog"], [aria-modal="true"]'
  private static readonly DIALOG_REFERENCE_ATTRIBUTES: readonly string[] = [
    'aria-labelledby',
    'aria-describedby',
  ]
  private static readonly PROSE_SELECTOR = 'h1,h2,h3,h4,h5,h6,p'
  /** A manual-key dialog is read only for its title and these headings. */
  private static readonly HEADING_SELECTOR = 'h1,h2,h3,h4,h5,h6'
  private static readonly DIALOG_TITLE_ATTRIBUTES: readonly string[] = [
    'aria-labelledby',
  ]
  /** Markup that may set a setup key inside a heading. */
  private static readonly KEY_MARKUP_SELECTOR =
    'strong,b,code,kbd,samp,mark,input'
  private static readonly DIALOG_TEXT_LEAF_SELECTOR = 'div,span'
  /** Setup scopes a manual-key view without QR media may describe itself in. */
  private static readonly MAX_SETUP_SCOPES =
    AuthenticatorEnrollmentSourceBound.MaxPictures

  private observedMedia: WeakRef<Element>[] = []
  private readonly visibility: RenderedElementVisibility
  constructor(private readonly browser: typeof globalThis) {
    this.visibility = new RenderedElementVisibility(browser)
  }

  private mediaEligibility(element: Element): MediaEligibility {
    // SVG media has no hidden property. Check both namespaces before layout.
    switch (
      element.hasAttribute('hidden') ||
      element.getAttribute('aria-hidden') === 'true'
    ) {
      case true:
        return MediaEligibility.Excluded
      case false:
        break
    }
    const rect = element.getBoundingClientRect()
    switch (
      rect.width < PageQrInstructions.MIN_QR_EDGE_PX ||
      rect.height < PageQrInstructions.MIN_QR_EDGE_PX ||
      rect.bottom <= 0 ||
      rect.right <= 0 ||
      rect.top >= this.browser.window.innerHeight ||
      rect.left >= this.browser.window.innerWidth
    ) {
      case true:
        return MediaEligibility.Excluded
      case false:
        break
    }
    const style = this.browser.window.getComputedStyle(element)
    switch (
      style.display === 'none' ||
      style.visibility === 'hidden' ||
      style.opacity === '0'
    ) {
      case true:
        return MediaEligibility.Excluded
      case false:
        break
    }
    const ratio = rect.width / Math.max(rect.height, 1)
    switch (ratio > 0.75 && ratio < 1.35) {
      case true:
        return MediaEligibility.Candidate
      case false:
        break
    }
    // SVG className is an SVGAnimatedString. The attribute works for both.
    const labels = [
      element.getAttribute('alt'),
      element.getAttribute('aria-label'),
      element.getAttribute('title'),
      element.id,
      element.getAttribute('class'),
    ]
      .join(' ')
      .toLowerCase()
    switch (/qr|otpauth|authenticator|2fa|totp/.test(labels)) {
      case true:
        return MediaEligibility.Candidate
      case false:
        return MediaEligibility.Excluded
    }
  }

  /**
   * Pre-consent copy only: never QR payloads or setup keys. With visible QR
   * media each one reports its nearby instructions. Without any, only an open
   * dialog can describe a manual-key view, through its labelled title and its
   * headings. Its description, paragraphs, and any heading holding emphasized,
   * code-like, or input markup stay out, because a site may print the key there.
   */
  metadata(): AuthenticationAuthenticatorSetupBatch {
    const media = this.collectQrMedia()
    this.observedMedia = media.map((item) => new WeakRef(item.element))
    switch (media.length === 0) {
      case false:
        return {
          visibleInstructionCopies: media.map((item) =>
            this.instructionCopy(
              this.nearbyInstructionCandidates(item.element),
            ),
          ),
          qrMedia: 'present',
        }
      case true:
        return {
          visibleInstructionCopies: Array.from(
            this.instructedManualKeyDialogs(),
            (dialog) => dialog.copy,
          ),
          qrMedia: 'absent',
        }
    }
  }

  /** Outermost dialogs in page order, each read only for its title and headings. */
  private *manualKeyDialogs(): Generator<SetupScope> {
    const dialogs = this.browser.document.querySelectorAll(
      PageQrInstructions.DIALOG_SCOPE_SELECTOR,
    )
    for (const dialog of dialogs) {
      switch (true) {
        case dialog instanceof HTMLElement:
          break
        case true:
        default:
          continue
      }
      switch (
        dialog.parentElement?.closest(
          PageQrInstructions.DIALOG_SCOPE_SELECTOR,
        ) instanceof Element
      ) {
        case true:
          continue
        case false:
          break
      }
      const request: DialogHeadingRequest = { dialog }
      yield {
        element: dialog,
        candidates: this.dialogHeadingCandidates(request),
      }
    }
  }

  /** Stop at the copy bound, or the first instructed dialog for a trusted capture. */
  private *instructedManualKeyDialogs(): Generator<InstructedDialog> {
    let count = 0
    for (const scope of this.manualKeyDialogs()) {
      const copy = this.instructionCopy(scope.candidates)
      switch (copy.trim().length) {
        case 0:
          continue
        default:
          yield { scope, copy }
      }
      count += 1
      switch (count === PageQrInstructions.MAX_SETUP_SCOPES) {
        case true:
          return
        case false:
          break
      }
    }
  }

  /** Re-query live DOM at consent, independently of the last passive scan. */
  setupElements(): SetupElements {
    const media = this.collectQrMedia()
    return { media, sources: this.setupKeySources(media) }
  }

  /**
   * The single setup scope nearest the instructions or QR, after the trusted
   * click: the first QR's dialog, section, or parent, or else the first
   * instructed manual-key dialog, anchored at its first instruction.
   */
  private setupKeySources(media: VisibleQrMedia): SetupKeySources {
    switch (media.length === 0) {
      case false:
        return media.slice(0, 1).flatMap((item) =>
          this.mediaScope(item.element).map((scope): SetupKeySource => ({
            scope,
            anchor: item.element,
          })),
        )
      case true:
        for (const { scope } of this.instructedManualKeyDialogs()) {
          return this.capturedInstructionElements(scope.candidates)
            .slice(0, 1)
            .map((anchor): SetupKeySource => ({ scope: scope.element, anchor }))
        }
        return []
    }
  }

  /** The dialog, section, or parent that frames one QR's instructions. */
  private mediaScope(media: Element): HTMLElement[] {
    const scopes = [
      media.closest(PageQrInstructions.DIALOG_SCOPE_SELECTOR),
      media.closest(PageQrInstructions.INSTRUCTION_SCOPE_SELECTOR),
      media.parentElement,
    ].filter((element) => element instanceof HTMLElement)
    return scopes.slice(0, 1)
  }

  private instructionCopy(candidates: InstructionCandidates): string {
    let copy = ''
    for (const instruction of this.capturedInstructionElements(candidates)) {
      copy = this.boundedInstructionCopy(`${copy}\n${instruction.innerText}`)
    }
    return copy
  }

  /** Visible candidates in order, without text that another one already holds. */
  private capturedInstructionElements(
    candidates: InstructionCandidates,
  ): HTMLElement[] {
    const captured: HTMLElement[] = []
    for (const candidate of candidates) {
      switch (this.instructionCandidateCapture(candidate)) {
        case InstructionElementCapture.Excluded:
          continue
        case InstructionElementCapture.Visible:
          break
      }
      const overlapsCaptured = captured.some(
        (kept) =>
          kept.contains(candidate.element) || candidate.element.contains(kept),
      )
      switch (overlapsCaptured) {
        case true:
          continue
        case false:
          captured.push(candidate.element)
      }
    }
    return captured
  }

  private nearbyInstructionCandidates(media: Element): InstructionCandidate[] {
    const dialog = media.closest(PageQrInstructions.DIALOG_SCOPE_SELECTOR)
    switch (true) {
      case dialog instanceof HTMLElement: {
        const request: DialogInstructionRequest = { dialog, media }
        return this.dialogInstructionCandidates(request)
      }
      case true:
        break
    }
    const scope = media.closest(PageQrInstructions.INSTRUCTION_SCOPE_SELECTOR)
    switch (true) {
      case scope instanceof HTMLElement:
        return this.scopeProseElements(scope).map(
          (element): InstructionCandidate => ({
            kind: InstructionCandidateKind.Prose,
            element,
          }),
        )
      case true:
      default:
        return this.adjacentInstructionCandidates(media)
    }
  }

  /**
   * The dialog's own label and description come first so they fit the copy
   * bound; its remaining headings, paragraphs, and text-bearing div/span
   * leaves follow in document order. Nested dialogs keep their own copy.
   */
  private dialogInstructionCandidates(
    request: DialogInstructionRequest,
  ): InstructionCandidate[] {
    const { dialog, media } = request
    const referenceRequest: DialogReferenceRequest = {
      dialog,
      attributes: PageQrInstructions.DIALOG_REFERENCE_ATTRIBUTES,
    }
    const references = this.dialogReferenceCandidates(referenceRequest)
    const contents = Array.from(
      dialog.querySelectorAll(
        `${PageQrInstructions.PROSE_SELECTOR},${PageQrInstructions.DIALOG_TEXT_LEAF_SELECTOR}`,
      ),
    )
      .filter((element) => element instanceof HTMLElement)
      .filter(
        (element) =>
          element.closest(PageQrInstructions.DIALOG_SCOPE_SELECTOR) === dialog,
      )
      .flatMap((element) => {
        const content: DialogContentRequest = { element, media }
        return this.dialogContentCandidates(content)
      })
    return [...references, ...contents]
  }

  /** The elements the dialog names through these attributes, which it contains. */
  private dialogReferenceCandidates(
    request: DialogReferenceRequest,
  ): InstructionCandidate[] {
    const { dialog, attributes } = request
    const referencedIds = attributes
      .map((attribute) => dialog.getAttribute(attribute))
      .filter((value) => typeof value === 'string')
      .join(' ')
      .split(/\s+/)
      .filter((id) => id.length > 0)
    return referencedIds
      .map((id) => this.browser.document.getElementById(id))
      .filter((element) => element instanceof HTMLElement)
      .filter((element) => dialog.contains(element))
      .map((element): InstructionCandidate => ({
        kind: InstructionCandidateKind.Prose,
        element,
      }))
  }

  /**
   * A dialog without QR media: its aria-labelledby title, then its own
   * headings. A title or heading holding emphasized, code-like, or input
   * markup is skipped, since a site may set the key there.
   */
  private dialogHeadingCandidates(
    request: DialogHeadingRequest,
  ): InstructionCandidate[] {
    const { dialog } = request
    const titleRequest: DialogReferenceRequest = {
      dialog,
      attributes: PageQrInstructions.DIALOG_TITLE_ATTRIBUTES,
    }
    const headings = Array.from(
      dialog.querySelectorAll(PageQrInstructions.HEADING_SELECTOR),
    )
      .filter((element) => element instanceof HTMLElement)
      .filter(
        (element) =>
          element.closest(PageQrInstructions.DIALOG_SCOPE_SELECTOR) === dialog,
      )
      .map((element): InstructionCandidate => ({
        kind: InstructionCandidateKind.Prose,
        element,
      }))
    return [
      ...this.dialogReferenceCandidates(titleRequest),
      ...headings,
    ].filter(
      (candidate) =>
        !(
          candidate.element.matches(PageQrInstructions.KEY_MARKUP_SELECTOR) ||
          candidate.element.querySelector(
            PageQrInstructions.KEY_MARKUP_SELECTOR,
          ) instanceof Element
        ),
    )
  }

  /**
   * Prose always qualifies. A div or span leaf qualifies only before the QR
   * media in document order, so text shown after the code (such as a setup
   * key revealed below it) never enters the instruction copy.
   */
  private dialogContentCandidates(
    request: DialogContentRequest,
  ): InstructionCandidate[] {
    const { element, media } = request
    switch (element.matches(PageQrInstructions.PROSE_SELECTOR)) {
      case true:
        return [{ kind: InstructionCandidateKind.Prose, element }]
      case false:
        break
    }
    const position = element.compareDocumentPosition(media)
    const precedesMedia =
      (position & Node.DOCUMENT_POSITION_FOLLOWING) !== 0 &&
      (position & Node.DOCUMENT_POSITION_CONTAINED_BY) === 0
    switch (precedesMedia) {
      case true:
        return [{ kind: InstructionCandidateKind.TextLeaf, element }]
      case false:
        return []
    }
  }

  /**
   * Ordinary page widgets often wrap their media in empty divs. Follow only
   * those media-only wrappers to the nearest preceding sibling branch, then
   * stop. Any text node, including whitespace, stops traversal without reading
   * its payload. Never search outward past text or read an ancestor's copy.
   */
  private adjacentInstructionCandidates(
    media: Element,
  ): InstructionCandidate[] {
    const directProse = [media.previousElementSibling, media.nextElementSibling]
      .filter((element) => element instanceof HTMLElement)
      .filter((element) => element.matches(PageQrInstructions.PROSE_SELECTOR))
    switch (directProse.length > 0) {
      case true:
        return directProse.map((element): InstructionCandidate => ({
          kind: InstructionCandidateKind.Prose,
          element,
        }))
      case false:
        break
    }
    let branch = media
    while (branch.parentElement instanceof HTMLElement) {
      const preceding = branch.previousElementSibling
      switch (true) {
        case preceding instanceof HTMLElement:
          return this.adjacentBranchCandidates(preceding)
        case true:
        default:
          break
      }
      const parent = branch.parentElement
      switch (
        parent.matches('div,span') &&
        parent.children.length === 1 &&
        !Array.from(parent.childNodes).some((node) => node instanceof Text)
      ) {
        case true:
          branch = parent
          break
        case false:
          return []
      }
    }
    return []
  }

  /** A single adjacent instruction branch, excluding other page surfaces. */
  private adjacentBranchCandidates(
    branch: HTMLElement,
  ): InstructionCandidate[] {
    const copySelector = `${PageQrInstructions.PROSE_SELECTOR},div,span`
    const otherSurface = `${PageQrInstructions.INSTRUCTION_SCOPE_SELECTOR},${PageQrInstructions.DIALOG_SCOPE_SELECTOR},main,aside,nav,header,footer,canvas,img,svg,input,textarea,select,button,code,pre,kbd,samp,[data-secret],[data-setup-key],[data-nook-backup-codes],[data-nook-backup-code]`
    switch (
      branch.matches(copySelector) &&
      !branch.matches(otherSurface) &&
      !(branch.querySelector(otherSurface) instanceof Element)
    ) {
      case false:
        return []
      case true:
        break
    }
    return [branch, ...branch.querySelectorAll(copySelector)]
      .filter((element) => element instanceof HTMLElement)
      .map((element): InstructionCandidate => {
        switch (element.matches(PageQrInstructions.PROSE_SELECTOR)) {
          case true:
            return { kind: InstructionCandidateKind.Prose, element }
          case false:
            return { kind: InstructionCandidateKind.TextLeaf, element }
        }
      })
  }

  /** Headings and paragraphs that belong to this section scope, not a nested one. */
  private scopeProseElements(scope: HTMLElement): HTMLElement[] {
    return Array.from(scope.querySelectorAll(PageQrInstructions.PROSE_SELECTOR))
      .filter((element) => element instanceof HTMLElement)
      .filter(
        (element) =>
          element.closest(PageQrInstructions.INSTRUCTION_SCOPE_SELECTOR) ===
          scope,
      )
  }

  mutationsRequireScan(records: AuthenticationMutationBatch): boolean {
    const targets = new Set<Node>()
    for (const record of records) {
      switch (record.type) {
        case 'childList':
        case 'characterData':
          targets.add(record.target)
          break
        case 'attributes':
          break
      }
    }
    switch (targets.size) {
      case 0:
        return false
      default:
        break
    }
    // Don't measure unrelated instructions or visit scopes after a match.
    for (const candidate of this.setupInstructionCandidates()) {
      const mutation: InstructionCandidateMutation = { candidate, targets }
      switch (this.mutatedInstructionCapture(mutation)) {
        case InstructionElementCapture.Visible:
          return true
        case InstructionElementCapture.Excluded:
          break
      }
    }
    return false
  }

  private mutatedInstructionCapture({
    candidate,
    targets,
  }: InstructionCandidateMutation): InstructionElementCapture {
    for (const target of targets) {
      switch (candidate.element.contains(target)) {
        case true:
          return this.instructionCandidateCapture(candidate)
        case false:
          break
      }
    }
    return InstructionElementCapture.Excluded
  }

  /** Check all manual dialog headings, including those that just became empty. */
  private *setupInstructionCandidates(): Generator<InstructionCandidate> {
    const media = this.collectQrMedia()
    switch (media.length) {
      case 0:
        for (const scope of this.manualKeyDialogs()) yield* scope.candidates
        return
      default:
        for (const item of media)
          yield* this.nearbyInstructionCandidates(item.element)
    }
  }

  private instructionCandidateCapture(
    candidate: InstructionCandidate,
  ): InstructionElementCapture {
    switch (this.instructionElementVisibility(candidate.element)) {
      case InstructionElementCapture.Excluded:
        return InstructionElementCapture.Excluded
      case InstructionElementCapture.Visible:
        break
    }
    switch (candidate.kind) {
      case InstructionCandidateKind.Prose:
        return InstructionElementCapture.Visible
      case InstructionCandidateKind.TextLeaf:
        return this.textLeafCapture(candidate.element)
    }
  }

  /** A div or span counts only for text it holds itself, not a wrapper's. */
  private textLeafCapture(element: HTMLElement): InstructionElementCapture {
    const ownsText = Array.from(element.childNodes).some(
      (node) => node instanceof Text && node.data.trim().length > 0,
    )
    switch (ownsText) {
      case true:
        return InstructionElementCapture.Visible
      case false:
        return InstructionElementCapture.Excluded
    }
  }

  private instructionElementVisibility(
    element: Element,
  ): InstructionElementCapture {
    switch (element instanceof HTMLElement) {
      case false:
        return InstructionElementCapture.Excluded
      case true:
        break
    }
    const forbidden =
      'input,textarea,select,button,code,pre,kbd,samp,[hidden],[aria-hidden="true"],[data-nook-backup-codes],[data-nook-backup-code],[data-secret],[data-setup-key]'
    switch (
      element.matches(forbidden) ||
      element.querySelector(forbidden) instanceof Element ||
      element.closest(forbidden) instanceof Element
    ) {
      case true:
        return InstructionElementCapture.Excluded
      case false:
        break
    }
    switch (this.visibility.rendering(element)) {
      case ElementRendering.Hidden:
        return InstructionElementCapture.Excluded
      case ElementRendering.Rendered:
        return InstructionElementCapture.Visible
    }
  }

  private boundedInstructionCopy(text: string): string {
    let copy = ''
    let bytes = 0
    const encoder = new TextEncoder()
    for (const character of text) {
      bytes += encoder.encode(character).length
      switch (bytes > 512) {
        case true:
          return copy
        case false:
          copy += character
          break
      }
    }
    return copy
  }

  private qrMedia(element: Element): QrMedia[] {
    switch (true) {
      case element instanceof HTMLCanvasElement:
        return [{ kind: QrMediaKind.Canvas, element }]
      case element instanceof HTMLImageElement:
        return [{ kind: QrMediaKind.Image, element }]
      case element instanceof SVGSVGElement:
        return [{ kind: QrMediaKind.Vector, element }]
      case true:
      default:
        return []
    }
  }

  /** Only read pre-consent instructions for media that can be a QR candidate. */
  idleMediaInstructionCopy(element: Element): string | false {
    switch (this.mediaEligibility(element)) {
      case MediaEligibility.Excluded:
        return false
      case MediaEligibility.Candidate:
        return this.instructionCopy(this.nearbyInstructionCandidates(element))
    }
  }

  idleDialogInstructionCopy(dialog: HTMLElement): string {
    const request: DialogHeadingRequest = { dialog }
    return this.instructionCopy(this.dialogHeadingCandidates(request))
  }

  get lastObservedMedia(): readonly WeakRef<Element>[] {
    return this.observedMedia
  }

  hasSetupSource(): boolean {
    return Boolean(
      this.browser.document.querySelector(
        PageQrInstructions.MEDIA_SELECTOR +
          ',' +
          PageQrInstructions.DIALOG_SCOPE_SELECTOR,
      ),
    )
  }

  /** Stop before measuring further page media once the request is full. */
  private collectQrMedia(): VisibleQrMedia {
    const media: QrMedia[] = []
    const elements = this.browser.document.querySelectorAll(
      PageQrInstructions.MEDIA_SELECTOR,
    )
    for (const element of elements) {
      const candidate = this.qrMedia(element)
      switch (candidate.length) {
        case 0:
          continue
        default:
          break
      }
      switch (this.mediaEligibility(element)) {
        case MediaEligibility.Excluded:
          continue
        case MediaEligibility.Candidate:
          media.push(...candidate)
          break
      }
      switch (media.length === AuthenticatorEnrollmentSourceBound.MaxPictures) {
        case true:
          return media
        case false:
          break
      }
    }
    return media
  }
}
