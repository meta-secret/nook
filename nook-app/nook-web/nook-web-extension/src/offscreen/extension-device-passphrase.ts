import type { NookDevicePassphraseSetup } from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from '../lib/session-operation-queue'

type SetupManager<Handle> = { begin_device_passphrase_setup(): Promise<Handle> }

enum SetupState {
  Idle = 'idle',
  AwaitingConfirmation = 'awaiting-confirmation',
}

type PendingSetup<Handle> =
  | { readonly kind: SetupState.Idle }
  | {
      readonly kind: SetupState.AwaitingConfirmation
      readonly handle: Handle
      readonly deadline: number
      readonly expiry: ReturnType<typeof setTimeout>
    }

/** The offscreen queue serializes device operations. Only confirmation
 * transfers the pending Rust handle. Expire it even if its page disappears
 * before it can send cancellation. */
export class ExtensionDevicePassphrase<
  Handle extends Pick<NookDevicePassphraseSetup, 'words' | 'free'>,
> {
  private pending: PendingSetup<Handle> = { kind: SetupState.Idle }

  async begin(manager: SetupManager<Handle>): Promise<string> {
    this.cancel()
    const handle = await manager.begin_device_passphrase_setup()
    this.pending = {
      kind: SetupState.AwaitingConfirmation,
      handle,
      deadline: Date.now() + 5 * 60_000,
      expiry: setTimeout(() => this.cancel(), 5 * 60_000),
    }
    try {
      return handle.words()
    } catch (error) {
      this.cancel()
      throw error
    }
  }

  take(): Handle {
    const pending = this.pending
    switch (pending.kind) {
      case SetupState.Idle:
        throw new SessionOperationFailure(SessionOperationFailureKind.Expired)
      case SetupState.AwaitingConfirmation:
        this.pending = { kind: SetupState.Idle }
        clearTimeout(pending.expiry)
        switch (Date.now() >= pending.deadline) {
          case true:
            pending.handle.free()
            throw new SessionOperationFailure(
              SessionOperationFailureKind.Expired,
            )
          case false:
            return pending.handle
        }
    }
  }

  cancel(): void {
    const pending = this.pending
    switch (pending.kind) {
      case SetupState.Idle:
        return
      case SetupState.AwaitingConfirmation:
        this.pending = { kind: SetupState.Idle }
        clearTimeout(pending.expiry)
        pending.handle.free()
    }
  }
}

export const pendingDevicePassphrase =
  new ExtensionDevicePassphrase<NookDevicePassphraseSetup>()
