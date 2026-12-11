import { Effect } from 'effect'
import {
  DeviceMode,
  type NookVaultManager,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import type {
  DeviceResult,
  SessionOperationContext,
} from './session-operations'
import { ExtensionSessionMessageType } from '../lib/extension-session-message-type'
import type { ExtensionSessionRequest } from './session-request-adapter'
import { DeviceProtectionSessionFailure } from '../lib/passkey-ceremony-error'
import { PasskeyBrowserBytes } from './session-key-material'

type ExtensionPasskeySetupPayload = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.FinishPasskeySetup }
>['payload']

export enum ExtensionPasskeySetupFailureKind {
  ManagerUnavailable = 'manager-unavailable',
  ProtectionFailed = 'protection-failed',
  AssociationFailed = 'association-failed',
  ActivationFailed = 'activation-failed',
}

export type ExtensionPasskeySetupRequest = {
  readonly payload: ExtensionPasskeySetupPayload
  readonly context: Pick<
    SessionOperationContext,
    'getManager' | 'activateSession'
  >
}

type SetupPromiseAttempt<A> = Parameters<
  typeof Effect.tryPromise<A, DeviceProtectionSessionFailure>
>[0]

/** Owns the browser setup sequence; Rust owns the protected wrapper and metadata. */
export class ExtensionPasskeySetup {
  constructor(private readonly request: ExtensionPasskeySetupRequest) {}

  readonly run = Effect.fnUntraced(function* (this: ExtensionPasskeySetup) {
    const managerAttempt: SetupPromiseAttempt<NookVaultManager> = {
      try: () => this.request.context.getManager(),
      catch: DeviceProtectionSessionFailure.capture(
        ExtensionPasskeySetupFailureKind.ManagerUnavailable,
      ),
    }
    const manager = yield* Effect.tryPromise(managerAttempt)
    yield* this.protect(manager)
    const recordAttempt: SetupPromiseAttempt<void> = {
      try: () =>
        manager.record_extension_passkey_creation(
          this.request.payload.passkeyLabel,
        ),
      catch: DeviceProtectionSessionFailure.capture(
        ExtensionPasskeySetupFailureKind.AssociationFailed,
      ),
    }
    yield* Effect.tryPromise(recordAttempt)
    const activationAttempt: SetupPromiseAttempt<DeviceResult> = {
      try: () => this.request.context.activateSession(),
      catch: DeviceProtectionSessionFailure.capture(
        ExtensionPasskeySetupFailureKind.ActivationFailed,
      ),
    }
    return yield* Effect.tryPromise(activationAttempt)
  })

  private protect(
    manager: NookVaultManager,
  ): Effect.Effect<void, DeviceProtectionSessionFailure> {
    const payload = this.request.payload
    const credentialId = PasskeyBrowserBytes.fromWire(payload.credentialId)
    const userHandle = PasskeyBrowserBytes.fromWire(payload.userHandle)
    const prfInput = PasskeyBrowserBytes.fromWire(payload.prfInput)
    const prfOutput = PasskeyBrowserBytes.fromWire(payload.prfOutput)
    const attempt: SetupPromiseAttempt<void> = {
      try: () =>
        manager.finish_device_protection_with_mode(
          credentialId,
          userHandle,
          prfInput,
          prfOutput,
          payload.deviceMode as DeviceMode,
        ),
      catch: DeviceProtectionSessionFailure.capture(
        ExtensionPasskeySetupFailureKind.ProtectionFailed,
      ),
    }
    return Effect.tryPromise(attempt).pipe(
      Effect.ensuring(
        Effect.sync(() => {
          credentialId.fill(0)
          userHandle.fill(0)
          prfInput.fill(0)
          prfOutput.fill(0)
        }),
      ),
    )
  }
}
