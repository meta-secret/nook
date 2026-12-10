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

type PopupImportDependencies = {
  seal: (input: ProtonPassPopupInput, signal: AbortSignal) => Promise<string>
  send: (message: ProtonPassImportMessage) => Promise<unknown>
}

/** Source credentials enter the local WASM sealer. Runtime IPC accepts its ciphertext only. */
export class ProtonPassPopupImport {
  constructor(private readonly dependencies: PopupImportDependencies) {}

  async run(
    input: ProtonPassPopupInput,
    signal: AbortSignal,
  ): Promise<BitwardenCloudImportResponse> {
    try {
      const { vaultStoreId } = input
      const sealedInput = await this.seal(input, signal)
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

  private async seal(
    input: ProtonPassPopupInput,
    signal: AbortSignal,
  ): Promise<string> {
    try {
      signal.throwIfAborted()
      return await this.dependencies.seal(input, signal)
    } finally {
      input.token = ''
    }
  }
}
