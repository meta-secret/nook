import type { BrowserRuntimeMessageValue } from './browser-runtime-message'
import {
  PROTON_PASS_POPUP_IMPORT,
  readBitwardenImportResponse,
  rejectedBitwardenImport,
  type ProtonPassImportMessage,
  type BitwardenCloudImportResponse,
} from './bitwarden-import-wire'

export type ProtonPassPopupInput = {
  vaultStoreId: string
  token: string
}

type PopupImportRequest = { input: ProtonPassPopupInput; signal: AbortSignal }

type PopupImportDependencies = {
  seal: (request: PopupImportRequest) => Promise<string>
  send: (
    message: ProtonPassImportMessage,
  ) => Promise<BrowserRuntimeMessageValue>
}

/** Source credentials enter the local WASM sealer. Runtime IPC accepts its ciphertext only. */
export class ProtonPassPopupImport {
  constructor(private readonly dependencies: PopupImportDependencies) {}

  async run(
    request: PopupImportRequest,
  ): Promise<BitwardenCloudImportResponse> {
    try {
      const {
        input: { vaultStoreId },
        signal,
      } = request
      const sealedInput = await this.seal(request)
      signal.throwIfAborted()
      const message: ProtonPassImportMessage = {
        type: PROTON_PASS_POPUP_IMPORT,
        payload: { vaultStoreId, sealedInput },
      }
      return readBitwardenImportResponse(await this.dependencies.send(message))
    } catch {
      return rejectedBitwardenImport
    }
  }

  private async seal(request: PopupImportRequest): Promise<string> {
    const { input, signal } = request
    try {
      signal.throwIfAborted()
      return await this.dependencies.seal(request)
    } finally {
      input.token = ''
    }
  }
}
