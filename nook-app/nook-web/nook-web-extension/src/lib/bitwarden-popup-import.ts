import type { PairedVaultSummary } from './paired-vaults'
import type { BrowserRuntimeMessageValue } from './browser-runtime-message'
import {
  BITWARDEN_POPUP_IMPORT,
  readBitwardenImportResponse,
  rejectedBitwardenImport,
  type BitwardenCloudImportMessage,
  BitwardenCloudRegion,
  type BitwardenCloudImportResponse,
} from './bitwarden-import-wire'

export type BitwardenPopupInput = {
  vaultStoreId: string
  region: BitwardenCloudRegion
  clientId: string
  clientSecret: string
  masterPassword: string
}

type DestinationSelection = {
  readonly vaults: readonly PairedVaultSummary[]
  readonly vaultStoreId: string
}

type PopupImportRequest = { input: BitwardenPopupInput; signal: AbortSignal }

type PopupImportDependencies = {
  seal: (request: PopupImportRequest) => Promise<string>
  send: (
    message: BitwardenCloudImportMessage,
  ) => Promise<BrowserRuntimeMessageValue>
}

/** Source credentials enter the local WASM sealer. Runtime IPC accepts its ciphertext only. */
export class BitwardenPopupImport {
  constructor(private readonly dependencies: PopupImportDependencies) {}

  destination(selection: DestinationSelection) {
    const { vaults, vaultStoreId } = selection
    if (!vaultStoreId && vaults.length === 1) return vaults[0]
    return vaults.find((vault) => vault.vaultStoreId === vaultStoreId)
  }

  keysUrl(region: BitwardenCloudRegion): string {
    switch (region) {
      case BitwardenCloudRegion.Us:
        return 'https://vault.bitwarden.com/#/settings/security/security-keys'
      case BitwardenCloudRegion.Eu:
        return 'https://vault.bitwarden.eu/#/settings/security/security-keys'
    }
  }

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
      const message: BitwardenCloudImportMessage = {
        type: BITWARDEN_POPUP_IMPORT,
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
      input.clientId = ''
      input.clientSecret = ''
      input.masterPassword = ''
    }
  }
}
