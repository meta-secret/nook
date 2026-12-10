import {
  NookBitwardenCloudImport,
  NookBitwardenCloudFailure,
  NookBitwardenCloudRegion,
  type NookVaultManager,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  rejectedBitwardenImport,
  type BitwardenCloudImportInput,
  type BitwardenCloudImportResponse,
} from '../lib/bitwarden-cloud-import'

type SessionImportRequest = {
  manager: NookVaultManager
  payload: BitwardenCloudImportInput
}

/** Provider account access and vault writes are handled by the same local WASM runtime. */
export async function importBitwardenCloud({
  manager,
  payload,
}: SessionImportRequest): Promise<BitwardenCloudImportResponse> {
  try {
    const destination = await manager.authorize_bitwarden_import_js(
      payload.vaultStoreId,
    )
    const source = await NookBitwardenCloudImport.connect_js(
      NookBitwardenCloudRegion[payload.region],
      payload.email,
      payload.clientId,
      payload.clientSecret,
      destination,
    )
    const report = await manager.import_bitwarden_cloud_js(
      source,
      payload.masterPassword,
    )
    try {
      return {
        kind: 'Imported',
        imported: report.imported,
        skippedDuplicates: report.skippedDuplicates,
        skippedUnsupported: report.skippedUnsupported,
        skippedOrganization: report.skippedOrganization,
        skippedDeleted: report.skippedDeleted,
      }
    } finally {
      report.free()
    }
  } catch (failure) {
    if (failure === NookBitwardenCloudFailure.UnsupportedUnlock)
      return { kind: 'UnsupportedEncryption' }
    return rejectedBitwardenImport
  } finally {
    payload.email = ''
    payload.clientId = ''
    payload.clientSecret = ''
    payload.masterPassword = ''
  }
}
