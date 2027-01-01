import { vi } from 'vitest'
import {
  SecretType,
  type NookSecretListItem,
  type NookSecretRecord,
} from '$lib/nook'
import { secret_type_name, type PersonalDataView } from '$app-wasm'

/** Owns complete generated secret projections used by component tests. */
export class SecretComponentTestFixture {
  static listItem(
    fields: Partial<NookSecretListItem> = {},
  ): NookSecretListItem {
    const overrides = { type: SecretType.Login, ...fields }
    return {
      account: '',
      backupCodeCount: 0,
      cardholderName: '',
      displayTitle: '',
      expirationMonth: '',
      expirationYear: '',
      expiresAt: '',
      fileName: '',
      free: vi.fn(),
      [Symbol.dispose]: vi.fn(),
      groupKey: '',
      id: 'secret-fixture',
      issuer: '',
      last4: '',
      mimeType: '',
      name: '',
      passkeyUserDisplayName: '',
      passkeyUserName: '',
      rpId: '',
      seedWordCount: 0,
      sizeBytes: 0,
      summary: '',
      title: '',
      typeName: secret_type_name(overrides.type),
      username: '',
      websiteHost: '',
      websiteUrl: '',
      ...overrides,
    }
  }

  static record(fields: Partial<NookSecretRecord> = {}): NookSecretRecord {
    return {
      account: '',
      algorithm: '',
      backupCodes: [],
      cardNumber: '',
      cardholderName: '',
      contentBase64: '',
      cvv: '',
      digits: 0,
      displayTitle: '',
      expirationMonth: '',
      expirationYear: '',
      expiresAt: '',
      fileName: '',
      free: vi.fn(),
      [Symbol.dispose]: vi.fn(),
      groupKey: '',
      id: 'secret-fixture',
      issuer: '',
      key: '',
      last4: '',
      matches_search: vi.fn(() => false),
      mimeType: '',
      name: '',
      note: '',
      notes: '',
      passkeyUserDisplayName: '',
      passkeyUserName: '',
      password: '',
      period: 0,
      get personalData(): PersonalDataView {
        throw new Error('Only personal-data records have a personal-data view.')
      },
      primaryCredential: '',
      rpId: '',
      seed: '',
      sizeBytes: 0,
      summary: '',
      title: '',
      totpSecret: '',
      type: SecretType.Login,
      username: '',
      websiteUrl: '',
      ...fields,
    }
  }
}
