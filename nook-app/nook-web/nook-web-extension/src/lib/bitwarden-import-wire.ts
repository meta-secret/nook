import { Schema } from 'effect'
import type { ParseOptions } from 'effect/SchemaAST'
import type { ExtensionSessionRequest } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm'

export const BITWARDEN_POPUP_IMPORT = 'nook:popup-bitwarden-import' as const

type SessionImport = Extract<
  ExtensionSessionRequest,
  { type: 'nook:extension-session-bitwarden-import' }
>
export type BitwardenSealedImport = Omit<SessionImport['payload'], 'queue'>
export type BitwardenCloudImportMessage = {
  type: typeof BITWARDEN_POPUP_IMPORT
  payload: BitwardenSealedImport
}

const popupPayload = Schema.Struct({
  vaultStoreId: Schema.String,
  sealedInput: Schema.String,
}) satisfies Schema.Codec<BitwardenSealedImport>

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

const strictFields: ParseOptions = { onExcessProperty: 'error' }
export function readBitwardenSealedInput(raw: unknown): BitwardenSealedImport {
  return Schema.decodeUnknownSync(popupPayload)(raw, strictFields)
}
export function readBitwardenImportResponse(
  raw: unknown,
): BitwardenCloudImportResponse {
  try {
    return Schema.decodeUnknownSync(result)(raw)
  } catch {
    return rejectedBitwardenImport
  }
}
