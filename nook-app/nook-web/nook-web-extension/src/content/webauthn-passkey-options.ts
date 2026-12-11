import { Schema } from 'effect'
import {
  ConcreteDecoderResultKind,
  runConcreteDecoder,
} from '../lib/concrete-decoder'
import type { WebsitePasskeyVaultOption } from '../lib/webauthn-messages'
import type { PasskeyOption } from './passkey-prompt'

type PasskeyAccount = NonNullable<PasskeyOption['account']>

type PasskeyAccountSchemaFields = {
  credentialId: typeof Schema.String
  userName: typeof Schema.String
  userDisplayName: typeof Schema.String
}
const passkeyAccountSchemaFields: PasskeyAccountSchemaFields = {
  credentialId: Schema.String,
  userName: Schema.String,
  userDisplayName: Schema.String,
}
const passkeyAccountSchema = Schema.Struct(
  passkeyAccountSchemaFields,
) satisfies Schema.Codec<PasskeyAccount>
type PasskeyOptionSchemaFields = {
  vaultStoreId: typeof Schema.String
  vaultName: typeof Schema.String
  account: Schema.optionalKey<typeof passkeyAccountSchema>
}
const passkeyOptionSchemaFields: PasskeyOptionSchemaFields = {
  vaultStoreId: Schema.String,
  vaultName: Schema.String,
  account: Schema.optionalKey(passkeyAccountSchema),
}
const passkeyOptionSchema = Schema.Struct(
  passkeyOptionSchemaFields,
) satisfies Schema.Codec<PasskeyOption>

const decodePasskeyOption = Schema.decodeUnknownEffect(passkeyOptionSchema)

export function decodePasskeyOptions(
  value: readonly WebsitePasskeyVaultOption[],
): PasskeyOption[] {
  if (!Array.isArray(value)) return []
  const options: PasskeyOption[] = []
  for (const candidate of value) {
    const decoded = runConcreteDecoder(decodePasskeyOption, candidate)
    if (decoded.kind === ConcreteDecoderResultKind.Decoded) {
      options.push(decoded.value)
    }
  }
  return options
}
