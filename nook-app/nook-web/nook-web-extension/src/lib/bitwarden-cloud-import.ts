import type { BrowserRuntimeMessageValue } from './browser-runtime-message'
import {
  NookBitwardenCloudRegion,
  NookBitwardenImportEnvelope,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { extensionWasmRuntime } from './nook-wasm'
import { BitwardenPopupImport } from './bitwarden-popup-import'
import type { BitwardenCloudImportMessage } from './bitwarden-import-wire'
export {
  BitwardenCloudOutcome,
  BitwardenCloudRegion,
} from './bitwarden-import-wire'

const dependencies: ConstructorParameters<typeof BitwardenPopupImport>[0] = {
  async seal({ input, signal }) {
    await extensionWasmRuntime.ensureNookWasm()
    signal.throwIfAborted()
    return NookBitwardenImportEnvelope.seal_js(
      input.vaultStoreId,
      NookBitwardenCloudRegion[input.region],
      input.email,
      input.clientId,
      input.clientSecret,
      input.masterPassword,
    )
  },
  send: (message) =>
    chrome.runtime.sendMessage<
      BitwardenCloudImportMessage,
      BrowserRuntimeMessageValue
    >(message),
}
export const bitwardenCloudImport = new BitwardenPopupImport(dependencies)
