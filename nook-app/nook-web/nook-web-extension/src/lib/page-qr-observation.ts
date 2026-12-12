import type { AuthenticationAuthenticatorSetupObservation } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import {
  CompanionWasmSessionMessageType,
  CompanionWasmAuthenticatorSetupResponseDecoder,
  type CompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  CompanionWasmRuntimeDeliveryKind,
  sendCompanionWasmRuntimeMessage,
} from '../../../nook-web-shared/src/extension/companion-wasm-runtime-transport'
import { Effect, Schema } from 'effect'
import { AuthenticationObservationPurpose } from './authentication-observation-purpose'
import { PageQrInstructions } from './page-qr-instructions'

enum SetupObservationPreparationKind {
  Unprepared = 'unprepared',
  Prepared = 'prepared',
}

export type AuthenticationAuthenticatorSetupSnapshot = {
  readonly metadataKey: string
  readonly observation: AuthenticationAuthenticatorSetupObservation
}

type SetupObservationPreparation =
  | { readonly kind: SetupObservationPreparationKind.Unprepared }
  | {
      readonly kind: SetupObservationPreparationKind.Prepared
      readonly snapshot: AuthenticationAuthenticatorSetupSnapshot
    }

/**
 * Keeps only a classified snapshot and its bounded metadata key. A fresh DOM
 * read revalidates each caller's snapshot even when responses arrive out of order.
 */
export class PageQrObservation {
  readonly instructions: PageQrInstructions
  private setupObservation: SetupObservationPreparation = {
    kind: SetupObservationPreparationKind.Unprepared,
  }

  constructor(private readonly browser: typeof globalThis) {
    this.instructions = new PageQrInstructions(browser)
  }

  prepare(
    purpose = AuthenticationObservationPurpose.Fresh,
  ): Promise<AuthenticationAuthenticatorSetupSnapshot> {
    return Effect.runPromise(
      Effect.gen(
        function* prepareSetupObservation(this: PageQrObservation) {
          const previous = this.setupObservation
          this.setupObservation = {
            kind: SetupObservationPreparationKind.Unprepared,
          }
          const metadata = this.instructions.metadata()
          const metadataKey = JSON.stringify(metadata)
          switch (true) {
            case purpose === AuthenticationObservationPurpose.PassiveScan &&
              previous.kind === SetupObservationPreparationKind.Prepared &&
              metadata.qrMedia === 'absent' &&
              metadata.visibleInstructionCopies.length === 0 &&
              previous.snapshot.metadataKey === metadataKey:
              this.setupObservation = previous
              return previous.snapshot
            case true:
              break
          }
          const message: CompanionWasmRuntimeMessage = {
            type: CompanionWasmSessionMessageType.AuthenticationAuthenticatorSetupObservation,
            payload: metadata,
            origin: this.browser.location.origin,
          }
          const delivery = yield* Effect.promise(() =>
            sendCompanionWasmRuntimeMessage(this.browser, message),
          )
          switch (delivery.kind) {
            case CompanionWasmRuntimeDeliveryKind.Unavailable:
              return yield* Effect.fail(
                new Error('Authenticator setup runtime unavailable.'),
              )
            case CompanionWasmRuntimeDeliveryKind.Delivered: {
              const { authenticatorSetupObservation: observation } =
                yield* Schema.decodeUnknownEffect(
                  CompanionWasmAuthenticatorSetupResponseDecoder,
                )(delivery.response).pipe(
                  Effect.mapError(
                    () =>
                      new Error(
                        'Authenticator setup runtime response rejected.',
                      ),
                  ),
                )
              const snapshot: AuthenticationAuthenticatorSetupSnapshot = {
                metadataKey,
                observation,
              }
              this.setupObservation = {
                kind: SetupObservationPreparationKind.Prepared,
                snapshot: Object.freeze(snapshot),
              }
              return snapshot
            }
          }
        }.bind(this),
      ),
    )
  }

  isCurrent(snapshot: AuthenticationAuthenticatorSetupSnapshot): boolean {
    return snapshot.metadataKey === JSON.stringify(this.instructions.metadata())
  }

  current(): AuthenticationAuthenticatorSetupObservation {
    switch (this.setupObservation.kind) {
      case SetupObservationPreparationKind.Unprepared:
        throw new Error('Authenticator setup observation is not prepared.')
      case SetupObservationPreparationKind.Prepared:
        switch (this.isCurrent(this.setupObservation.snapshot)) {
          case true:
            return this.setupObservation.snapshot.observation
          case false:
            throw new Error('Authenticator setup observation is stale.')
        }
    }
  }
}
