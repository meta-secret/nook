import {
  NookBitwardenCloudFailure,
  type NookVaultManager,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  BitwardenCloudOutcome,
  rejectedBitwardenImport,
  type BitwardenSealedImport,
  type BitwardenCloudImportResponse,
} from '../lib/bitwarden-import-wire'

type SessionImportRequest = {
  manager: NookVaultManager
  payload: BitwardenSealedImport
  signal: AbortSignal
}

/** The signal is shared with the destination transaction and is revoked by device lock. */
export async function importBitwardenCloud({
  manager,
  payload,
  signal,
}: SessionImportRequest): Promise<BitwardenCloudImportResponse> {
  try {
    signal.throwIfAborted()
    const authorization = await manager.open_bitwarden_cloud_envelope_js(
      payload.vaultStoreId,
      payload.sealedInput,
    )
    if (signal.aborted) {
      authorization.free()
      return rejectedBitwardenImport
    }
    const source = await authorization.download_js(signal)
    if (signal.aborted) {
      source.free()
      return rejectedBitwardenImport
    }
    const report = await manager.commit_bitwarden_envelope_js(source, signal)
    try {
      return {
        kind: BitwardenCloudOutcome.Imported,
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
      return { kind: BitwardenCloudOutcome.UnsupportedEncryption }
    return rejectedBitwardenImport
  } finally {
    payload.sealedInput = ''
  }
}
