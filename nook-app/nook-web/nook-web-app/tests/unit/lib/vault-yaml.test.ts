import { describe, expect, it } from 'vitest'
import { parseVaultEventLogSnapshot } from '../../../e2e/vault-yaml'

function joinEvent(deviceId: string): string {
  return `schema_version: 3
signature: ed25519:fixture
created_at: '2026-12-15T00:00:00Z'
operations:
  - type: join-requested
    device_id: ${deviceId}
    encryption_public_key: fixture
`
}

describe('provider event YAML', () => {
  it.each(['1234e12345678901', '0001e00000000002', '0000123456789012'])(
    'retains the exact unquoted device ID %s',
    (deviceId) => {
      const snapshot = parseVaultEventLogSnapshot([joinEvent(deviceId)])
      expect(snapshot.joinEntries).toEqual([{ deviceId, publicKey: 'fixture' }])
    },
  )

  it('rejects numeric values outside the AppId format', () => {
    expect(() => parseVaultEventLogSnapshot([joinEvent('42')])).toThrow(
      'device_id must be a string',
    )
  })
})
