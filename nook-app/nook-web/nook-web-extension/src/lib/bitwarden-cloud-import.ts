import { Schema } from 'effect'
import type { ExtensionSessionRequest } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm'

export const BITWARDEN_POPUP_IMPORT = 'nook:popup-bitwarden-import' as const

type SessionImport = Extract<
  ExtensionSessionRequest,
  { type: 'nook:extension-session-bitwarden-import' }
>
export type BitwardenCloudImportInput = Omit<SessionImport['payload'], 'queue'>
export type BitwardenCloudImportMessage = {
  type: typeof BITWARDEN_POPUP_IMPORT
  payload: BitwardenCloudImportInput
}

const popupPayload = Schema.Struct({
  vaultStoreId: Schema.String,
  region: Schema.Literals(['Us', 'Eu']),
  email: Schema.String,
  clientId: Schema.String,
  clientSecret: Schema.String,
  masterPassword: Schema.String,
}) satisfies Schema.Codec<BitwardenCloudImportInput>

const count = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))
const result = Schema.Union([
  Schema.Struct({
    kind: Schema.Literal('Imported'),
    imported: count,
    skippedDuplicates: count,
    skippedUnsupported: count,
    skippedOrganization: count,
    skippedDeleted: count,
  }),
  Schema.Struct({ kind: Schema.Literal('Rejected') }),
  Schema.Struct({ kind: Schema.Literal('UnsupportedEncryption') }),
])
export type BitwardenCloudImportResponse = typeof result.Type
export const rejectedBitwardenImport: BitwardenCloudImportResponse = {
  kind: 'Rejected',
}

export const readBitwardenCloudInput = Schema.decodeUnknownSync(popupPayload)
export function readBitwardenImportResponse(
  raw: unknown,
): BitwardenCloudImportResponse {
  try {
    return Schema.decodeUnknownSync(result)(raw)
  } catch {
    return rejectedBitwardenImport
  }
}

export const bitwardenCloudImport = {
  async run(
    payload: BitwardenCloudImportInput,
  ): Promise<BitwardenCloudImportResponse> {
    const message: BitwardenCloudImportMessage = {
      type: BITWARDEN_POPUP_IMPORT,
      payload,
    }
    try {
      const response = await chrome.runtime.sendMessage<
        BitwardenCloudImportMessage,
        unknown
      >(message)
      return readBitwardenImportResponse(response)
    } catch {
      return rejectedBitwardenImport
    }
  },
}
