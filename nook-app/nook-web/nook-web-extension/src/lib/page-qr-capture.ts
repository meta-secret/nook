import type { AuthenticationAuthenticatorSetupObservation } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  CompanionWasmRuntimeDeliveryKind,
  sendCompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-transport'
import { Exit, Schema } from 'effect'
import { AuthenticationObservationPurpose } from './authentication-observation-purpose'
import type { AuthenticationMutationBatch } from '../../../nook-web-shared/src/extension/authentication-fact-attributes'
import { QrPictureCaptureKind, QrMediaRaster } from './qr-media-raster'
import { AuthenticatorEnrollmentCandidatesDecoder } from '../../../nook-web-shared/src/extension/authenticator-enrollment-candidates'
import type { VisibleQrMedia } from './page-qr-instructions'
import { SetupKeyTextCandidates } from './setup-key-candidates'
import type {
  NookAuthenticatorEnrollmentCandidateSource,
  NookAuthenticatorEnrollmentCandidates,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  PageQrObservation,
  type AuthenticationAuthenticatorSetupSnapshot,
} from './page-qr-observation'

export type { AuthenticationAuthenticatorSetupSnapshot }

/** One Rust-accepted candidate; its label is the source and 1-based ordinal. */
export type DecodedOtpauthCandidate = {
  readonly source: NookAuthenticatorEnrollmentCandidateSource
  readonly ordinal: number
  otpauthUri: string
}

export enum DecodeVisibleOtpauthCandidatesResultStatus {
  Ready = 'ready',
  Empty = 'empty',
  Ambiguous = 'ambiguous',
  /** The offscreen decoder or its reply was unavailable. */
  Failed = 'failed',
}

type DecodedOtpauthCandidates = DecodedOtpauthCandidate[]

export type DecodedOtpauthCandidatesResult = {
  readonly status: DecodeVisibleOtpauthCandidatesResultStatus
  readonly candidates: DecodedOtpauthCandidates
}

/** How the content script reads the offscreen reply: Rust's candidates or a failure. */
type CandidatesDecodeOutcome = {
  readonly onFailure: () => DecodedOtpauthCandidatesResult
  readonly onSuccess: (
    accepted: NookAuthenticatorEnrollmentCandidates,
  ) => DecodedOtpauthCandidatesResult
}

/** Browser API shared by idle observers and the trusted enrollment flow. */
class PageQrCapture {
  private readonly observation: PageQrObservation
  private readonly raster: QrMediaRaster
  private readonly setupKeyTexts: SetupKeyTextCandidates

  constructor(private readonly browser: typeof globalThis) {
    this.observation = new PageQrObservation(browser)
    this.raster = new QrMediaRaster(browser)
    this.setupKeyTexts = new SetupKeyTextCandidates(browser)
  }

  hasSetupSource(): boolean {
    return this.observation.instructions.hasSetupSource()
  }

  get lastObservedMedia(): readonly WeakRef<Element>[] {
    return this.observation.instructions.lastObservedMedia
  }

  idleMediaInstructionCopy(element: Element): string | false {
    return this.observation.instructions.idleMediaInstructionCopy(element)
  }

  idleDialogInstructionCopy(dialog: HTMLElement): string {
    return this.observation.instructions.idleDialogInstructionCopy(dialog)
  }

  authenticationAuthenticatorSetupMutationsRequireScan(
    records: AuthenticationMutationBatch,
  ): boolean {
    return this.observation.instructions.mutationsRequireScan(records)
  }

  prepareAuthenticationAuthenticatorSetupObservation(
    purpose = AuthenticationObservationPurpose.Fresh,
  ): Promise<AuthenticationAuthenticatorSetupSnapshot> {
    return this.observation.prepare(purpose)
  }

  authenticationAuthenticatorSetupSnapshotIsCurrent(
    snapshot: AuthenticationAuthenticatorSetupSnapshot,
  ): boolean {
    return this.observation.isCurrent(snapshot)
  }

  authenticationAuthenticatorSetupObservation(): AuthenticationAuthenticatorSetupObservation {
    return this.observation.current()
  }

  private finalizeOtpauthCandidates(
    candidates: DecodedOtpauthCandidates,
  ): DecodedOtpauthCandidatesResult {
    switch (candidates.length) {
      case 0:
        return {
          status: DecodeVisibleOtpauthCandidatesResultStatus.Empty,
          candidates,
        }
      case 1:
        return {
          status: DecodeVisibleOtpauthCandidatesResultStatus.Ready,
          candidates,
        }
      default:
        return {
          status: DecodeVisibleOtpauthCandidatesResultStatus.Ambiguous,
          candidates,
        }
    }
  }

  private failedCandidates(): DecodedOtpauthCandidatesResult {
    return {
      status: DecodeVisibleOtpauthCandidatesResultStatus.Failed,
      candidates: [],
    }
  }

  /** Rasterizes each visible QR once; unreadable media is skipped. */
  private async capturedPictures(media: VisibleQrMedia): Promise<string[]> {
    const pictureDataUrls: string[] = []
    for (const item of media) {
      const capture = await this.raster.opaquePicture(item)
      switch (capture.kind) {
        case QrPictureCaptureKind.Unavailable:
          continue
        case QrPictureCaptureKind.Captured:
          pictureDataUrls.push(capture.pngDataUrl)
      }
    }
    return pictureDataUrls
  }

  /**
   * Runs only after the trusted **Add 2FA from this page** click. The content
   * script rasterizes the visible QR media and reads bounded setup-key text
   * candidates from the nearest setup scope; the offscreen document decodes the
   * pictures and Rust returns only the otpauth candidates it accepts.
   */
  async resolveVisibleOtpauthCandidates(): Promise<DecodedOtpauthCandidatesResult> {
    const { media, sources } = this.observation.instructions.setupElements()
    const setupKeyTexts = this.setupKeyTexts.collect(sources)
    const pictureDataUrls = await this.capturedPictures(media)
    const message: CompanionWasmRuntimeMessage = {
      type: CompanionWasmSessionMessageType.ResolveAuthenticatorEnrollmentCandidates,
      payload: {
        pictureDataUrls,
        setupKeyTexts,
      },
      origin: this.browser.location.origin,
    }
    const delivery = await sendCompanionWasmRuntimeMessage(
      this.browser,
      message,
    ).finally(() => {
      // The page keeps no copy of the captured pictures or texts once sent.
      pictureDataUrls.fill('')
      setupKeyTexts.fill('')
    })
    switch (delivery.kind) {
      case CompanionWasmRuntimeDeliveryKind.Unavailable:
        return this.failedCandidates()
      case CompanionWasmRuntimeDeliveryKind.Delivered:
        break
    }
    const outcome: CandidatesDecodeOutcome = {
      onFailure: () => this.failedCandidates(),
      onSuccess: ({ candidates: accepted }) =>
        this.finalizeOtpauthCandidates(
          [...accepted.entries()].map(
            ([index, candidate]): DecodedOtpauthCandidate => ({
              ...candidate,
              ordinal:
                accepted
                  .slice(0, index)
                  .filter((earlier) => earlier.source === candidate.source)
                  .length + 1,
            }),
          ),
        ),
    }
    return Exit.match(
      Schema.decodeUnknownExit(AuthenticatorEnrollmentCandidatesDecoder)(
        delivery.response,
      ),
      outcome,
    )
  }

  clearOtpauthCandidate(candidate: DecodedOtpauthCandidate): void {
    candidate.otpauthUri = ''
  }
}

export const pageQrCapture = new PageQrCapture(globalThis)
