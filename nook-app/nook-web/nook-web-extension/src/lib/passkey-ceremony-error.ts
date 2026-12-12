import {
  passkey_ceremony_failure,
  read_nook_failure,
  type NookFailure,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from './session-operation-queue'

import { ExtensionSessionMessageType } from './extension-session-message-type'
export enum ExtensionPasskeySetupFailureKind {
  ManagerUnavailable = 'manager-unavailable',
  ProtectionFailed = 'protection-failed',
  AssociationFailed = 'association-failed',
  ActivationFailed = 'activation-failed',
}

type DeviceProtectionStage =
  ExtensionPasskeySetupFailureKind | ExtensionSessionMessageType
interface DeviceProtectionRejection {
  readonly stage: DeviceProtectionStage
  readonly failure: NookFailure
}

/** Only the extension's own device operations transport a typed cause. */
export class DeviceProtectionSessionFailure extends SessionOperationFailure {
  private static readonly operations: readonly ExtensionSessionMessageType[] = [
    ExtensionSessionMessageType.BeginPasskeySetup,
    ExtensionSessionMessageType.FinishPasskeySetup,
    ExtensionSessionMessageType.RecoverPasskey,
    ExtensionSessionMessageType.UnlockOptions,
    ExtensionSessionMessageType.UnlockPasskey,
    ExtensionSessionMessageType.CreatePin,
    ExtensionSessionMessageType.UnlockPin,
  ]

  static readonly stages: readonly DeviceProtectionStage[] = [
    ...DeviceProtectionSessionFailure.operations,
    ...Object.values(ExtensionPasskeySetupFailureKind),
  ]

  static admits(type: string): boolean {
    return this.operations.some((operation) => operation === type)
  }

  readonly stage: DeviceProtectionStage
  readonly failure: NookFailure

  constructor(request: DeviceProtectionRejection) {
    super(SessionOperationFailureKind.Failed)
    this.stage = request.stage
    this.failure = request.failure
  }

  static capture(stage: DeviceProtectionStage) {
    return (cause: unknown): DeviceProtectionSessionFailure => {
      const request: DeviceProtectionRejection = {
        stage,
        failure: PasskeyCeremonyFailure.caught(cause),
      }
      return new DeviceProtectionSessionFailure(request)
    }
  }
}

/** The app key's browser ceremony never keeps a credential or a DOM message. */
export class PasskeyCeremonyFailure extends Error {
  private constructor(readonly failure: NookFailure) {
    super()
  }

  static blocked(): PasskeyCeremonyFailure {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'passkey', detail: 'ceremonyBlocked' },
    }
    return new PasskeyCeremonyFailure(failure)
  }

  static unavailable(): PasskeyCeremonyFailure {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'passkey', detail: 'unavailable' },
    }
    return new PasskeyCeremonyFailure(failure)
  }

  static missingPrf(): PasskeyCeremonyFailure {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'passkey', detail: 'prfUnavailable' },
    }
    return new PasskeyCeremonyFailure(failure)
  }

  static aborted(): PasskeyCeremonyFailure {
    const failure: NookFailure = {
      kind: 'refusal',
      detail: { kind: 'passkey', detail: 'ceremonyAborted' },
    }
    return new PasskeyCeremonyFailure(failure)
  }

  static browser(cause: unknown): PasskeyCeremonyFailure {
    switch (true) {
      case cause instanceof PasskeyCeremonyFailure:
        return cause
      case cause instanceof Error:
      case cause instanceof DOMException:
        return new PasskeyCeremonyFailure(passkey_ceremony_failure(cause))
      case true:
        break
    }
    return new PasskeyCeremonyFailure(this.caught(cause))
  }

  static caught(cause: unknown): NookFailure {
    switch (true) {
      case cause instanceof PasskeyCeremonyFailure:
        return cause.failure
      case cause instanceof Error:
        return read_nook_failure(cause)
      case true:
        break
    }
    return { kind: 'foreign', detail: { class: 'nonError' } }
  }

  static reported(cause: unknown): NookFailure | SessionOperationFailure {
    switch (true) {
      case cause instanceof DeviceProtectionSessionFailure:
        return cause.failure
      case cause instanceof SessionOperationFailure:
        return cause
      case true:
        break
    }
    return this.caught(cause)
  }

  /** The offscreen reply crossed a structured-clone boundary. Let Rust
   * admit its cause again before treating it as a Nook failure. */
  static session(
    response: unknown,
  ): PasskeyCeremonyFailure | SessionOperationFailure {
    switch (true) {
      case typeof response === 'object' && !!response && 'error' in response:
        switch (response.error) {
          case SessionOperationFailureKind.Expired:
          case SessionOperationFailureKind.Locked:
            return new SessionOperationFailure(response.error)
          case SessionOperationFailureKind.Failed:
            switch (true) {
              case 'cause' in response: {
                const options: ErrorOptions = { cause: response.cause }
                const rejection = new Error('', options)
                rejection.name = 'NookFailure'
                const failure = read_nook_failure(rejection)
                switch (true) {
                  case 'stage' in response:
                    for (const stage of DeviceProtectionSessionFailure.stages) {
                      switch (response.stage) {
                        case stage: {
                          const request: DeviceProtectionRejection = {
                            stage,
                            failure,
                          }
                          return new DeviceProtectionSessionFailure(request)
                        }
                      }
                    }
                    break
                  case true:
                    break
                }
                return new PasskeyCeremonyFailure(failure)
              }
              case true:
                break
            }
        }
        break
      case true:
        break
    }
    return new SessionOperationFailure(SessionOperationFailureKind.Failed)
  }
}
