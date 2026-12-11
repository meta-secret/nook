import type { BrowserRuntimeMessageValue } from './browser-runtime-message'
import type { ExtensionSessionResponse } from '../offscreen/session'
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

type PopupFields = {
  vaultStoreId: typeof Schema.String
  sealedInput: typeof Schema.String
}
const popupFields: PopupFields = {
  vaultStoreId: Schema.String,
  sealedInput: Schema.String,
}
const popupPayload = Schema.Struct(
  popupFields,
) satisfies Schema.Codec<BitwardenSealedImport>

const count = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0))
type OutcomeFields<K extends BitwardenCloudOutcome> = {
  kind: Schema.Literal<K>
}
type ImportedFields = OutcomeFields<BitwardenCloudOutcome.Imported> & {
  imported: typeof count
  skippedDuplicates: typeof count
  skippedUnsupported: typeof count
  skippedOrganization: typeof count
  skippedDeleted: typeof count
}
const importedFields: ImportedFields = {
  kind: Schema.Literal(BitwardenCloudOutcome.Imported),
  imported: count,
  skippedDuplicates: count,
  skippedUnsupported: count,
  skippedOrganization: count,
  skippedDeleted: count,
}
const rejectedFields: OutcomeFields<BitwardenCloudOutcome.Rejected> = {
  kind: Schema.Literal(BitwardenCloudOutcome.Rejected),
}
const unsupportedFields: OutcomeFields<BitwardenCloudOutcome.UnsupportedEncryption> =
  {
    kind: Schema.Literal(BitwardenCloudOutcome.UnsupportedEncryption),
  }
const result = Schema.Union([
  Schema.Struct(importedFields),
  Schema.Struct(rejectedFields),
  Schema.Struct(unsupportedFields),
])
export type BitwardenCloudImportResponse = typeof result.Type
export const rejectedBitwardenImport: BitwardenCloudImportResponse = {
  kind: BitwardenCloudOutcome.Rejected,
}

const strictFields: ParseOptions = { onExcessProperty: 'error' }
export function readBitwardenSealedInput(
  raw: BrowserRuntimeMessageValue,
): BitwardenSealedImport {
  return Schema.decodeUnknownSync(popupPayload)(raw, strictFields)
}
export function readBitwardenImportResponse(
  raw: BrowserRuntimeMessageValue | ExtensionSessionResponse,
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
