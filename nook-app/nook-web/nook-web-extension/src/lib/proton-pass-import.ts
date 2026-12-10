import type { BrowserRuntimeMessageValue } from './browser-runtime-message'
import { NookProtonPassImportEnvelope } from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { extensionWasmRuntime } from './nook-wasm'
import { ProtonPassPopupImport } from './proton-pass-popup-import'
import type { ProtonPassImportMessage } from './bitwarden-import-wire'
export { BitwardenCloudOutcome as ProtonPassOutcome } from './bitwarden-import-wire'

const dependencies: ConstructorParameters<typeof ProtonPassPopupImport>[0] = {
  async seal({ input, signal }) {
    await extensionWasmRuntime.ensureNookWasm()
    signal.throwIfAborted()
    return NookProtonPassImportEnvelope.seal_js(input.vaultStoreId, input.token)
  },
  send: (message) =>
    chrome.runtime.sendMessage<
      ProtonPassImportMessage,
      BrowserRuntimeMessageValue
    >(message),
}
export const protonPassImport = new ProtonPassPopupImport(dependencies)
