import type { NookWordPinSetup } from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  SessionOperationFailure,
  SessionOperationFailureKind,
} from '../lib/session-operation-queue'

type SetupManager<Handle> = { begin_word_pin_setup(): Promise<Handle> }

type PendingSetup<Handle> = {
  readonly handle: Handle
  readonly deadline: number
  readonly expiry: ReturnType<typeof setTimeout>
}

/** The offscreen queue serializes device operations. Only confirmation
 * transfers the pending Rust handle. Expire it even if its page disappears
 * before it can send cancellation. */
export class ExtensionWordPin<
  Handle extends Pick<NookWordPinSetup, 'words' | 'free'>,
> {
  private pending: PendingSetup<Handle> | undefined

  async begin(manager: SetupManager<Handle>): Promise<string> {
    this.cancel()
    const handle = await manager.begin_word_pin_setup()
    this.pending = {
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
    if (!pending || Date.now() >= pending.deadline) {
      this.cancel()
      throw new SessionOperationFailure(SessionOperationFailureKind.Expired)
    }
    this.pending = undefined
    clearTimeout(pending.expiry)
    return pending.handle
  }

  cancel(): void {
    const pending = this.pending
    if (!pending) return
    this.pending = undefined
    clearTimeout(pending.expiry)
    pending.handle.free()
  }
}

export const pendingWordPin = new ExtensionWordPin<NookWordPinSetup>()
