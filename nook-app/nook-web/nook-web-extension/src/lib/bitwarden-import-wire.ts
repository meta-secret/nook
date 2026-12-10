import { Schema } from 'effect'
import type { ParseOptions } from 'effect/SchemaAST'
import type { ExtensionSessionRequest } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm'

import type { ExtensionSessionMessageType } from './extension-session-message-type'

export enum BitwardenCloudRegion {
  Us = 'Us',
  Eu = 'Eu',
}

export enum BitwardenCloudOutcome {
  Imported = 'Imported',
  Rejected = 'Rejected',
  UnsupportedEncryption = 'UnsupportedEncryption',
}

export const BITWARDEN_POPUP_IMPORT = 'nook:popup-bitwarden-import' as const

type SessionImport = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.BitwardenImport }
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
    kind: Schema.Literal(BitwardenCloudOutcome.Imported),
    imported: count,
    skippedDuplicates: count,
    skippedUnsupported: count,
    skippedOrganization: count,
    skippedDeleted: count,
  }),
  Schema.Struct({ kind: Schema.Literal(BitwardenCloudOutcome.Rejected) }),
  Schema.Struct({
    kind: Schema.Literal(BitwardenCloudOutcome.UnsupportedEncryption),
  }),
])
export type BitwardenCloudImportResponse = typeof result.Type
export const rejectedBitwardenImport: BitwardenCloudImportResponse = {
  kind: BitwardenCloudOutcome.Rejected,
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

export const PROTON_PASS_POPUP_IMPORT = 'nook:popup-proton-pass-import' as const

type ProtonPassSessionImport = Extract<
  ExtensionSessionRequest,
  { type: typeof ExtensionSessionMessageType.ProtonPassImport }
>

export type ProtonPassImportMessage = {
  type: typeof PROTON_PASS_POPUP_IMPORT
  payload: Omit<ProtonPassSessionImport['payload'], 'queue'>
}
