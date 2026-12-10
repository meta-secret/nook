import {
  BITWARDEN_POPUP_IMPORT,
  readBitwardenImportResponse,
  rejectedBitwardenImport,
  type BitwardenCloudImportMessage,
  type BitwardenCloudImportResponse,
} from './bitwarden-import-wire'
import type { NookBitwardenCloudRegion } from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'

export type BitwardenPopupInput = {
  vaultStoreId: string
  region: keyof typeof NookBitwardenCloudRegion
  email: string
  clientId: string
  clientSecret: string
  masterPassword: string
}

type PopupImportDependencies = {
  seal: (input: BitwardenPopupInput) => Promise<string>
  send: (message: BitwardenCloudImportMessage) => Promise<unknown>
}

/** Source credentials enter the local WASM sealer. Runtime IPC accepts its ciphertext only. */
export class BitwardenPopupImport {
  constructor(private readonly dependencies: PopupImportDependencies) {}

  async run(input: BitwardenPopupInput): Promise<BitwardenCloudImportResponse> {
    try {
      const { vaultStoreId } = input
      const sealedInput = await this.seal(input)
      const message: BitwardenCloudImportMessage = {
        type: BITWARDEN_POPUP_IMPORT,
        payload: { vaultStoreId, sealedInput },
      }
      return readBitwardenImportResponse(await this.dependencies.send(message))
    } catch {
      return rejectedBitwardenImport
    }
  }

  private async seal(input: BitwardenPopupInput): Promise<string> {
    try {
      return await this.dependencies.seal(input)
    } finally {
      input.email = ''
      input.clientId = ''
      input.clientSecret = ''
      input.masterPassword = ''
    }
  }
}
