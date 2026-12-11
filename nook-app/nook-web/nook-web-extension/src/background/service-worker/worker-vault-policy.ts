import { Effect } from 'effect'
import { companionWasmReady } from '../../../../nook-web-shared/src/extension/companion-ready'
import { is_nook_vault_app_url } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

type VaultCheckReply =
  | { readonly ok: true; readonly result: boolean }
  | { readonly ok: false; readonly reason: 'companion-wasm-unavailable' }

/** Startup and post-lock cleanup both run without an open session document. */
export class WorkerVaultPolicy {
  private static readonly unavailable: VaultCheckReply = {
    ok: false,
    reason: 'companion-wasm-unavailable',
  }

  static async isVaultApp(url: string): Promise<boolean> {
    await companionWasmReady
    return is_nook_vault_app_url(url, __NOOK_SIMPLE_VAULT_URL__)
  }

  /** Chrome supplies the authorized frame URL. Ignore caller-provided URLs. */
  static replyToSender(
    sender: chrome.runtime.MessageSender,
  ): Promise<VaultCheckReply> {
    const url = sender.url
    switch (true) {
      case !url:
        return Promise.resolve(WorkerVaultPolicy.unavailable)
      case true:
        break
    }
    return Effect.runPromise(
      Effect.tryPromise(() => WorkerVaultPolicy.isVaultApp(url)).pipe(
        Effect.map((result): VaultCheckReply => ({ ok: true, result })),
        Effect.catch(() => Effect.succeed(WorkerVaultPolicy.unavailable)),
      ),
    )
  }
}
