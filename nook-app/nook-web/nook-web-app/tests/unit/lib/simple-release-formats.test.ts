import { expect, test } from 'vitest'
import {
  simple_compatibility_kinds,
  simple_keyring_schema,
  simple_release_capabilities,
  simple_release_compatibility,
  simple_vault_format_lineage,
  type SimpleKeyringHeader,
  type SimpleLocalInventory,
} from '$app-wasm'

test('the compiled Simple reader only confirms current keyrings', () => {
  const writer = simple_keyring_schema()
  expect(writer.version).toBe('2.0.0')
  expect(writer.envelopeVersion).toBe(2)
  const capabilities = simple_release_capabilities()
  expect(capabilities.readerProfile).toBe('simple-browser-keyring-v2')

  const source = {
    tag: 'v4.0.0',
    path: '/releases/v4.0.0/',
    commit: 'a'.repeat(40),
    sourceSha256: 'ab'.repeat(32),
  }
  const release = {
    ...source,
    vaultCapabilityEvidence: source,
    vaultCapabilities: capabilities,
    vaultFormatLineage: simple_vault_format_lineage(),
  }
  const catalog = { releases: [release] }
  const catalogJson = JSON.stringify(catalog)
  const kinds = simple_compatibility_kinds()
  const headers: ReadonlyArray<{
    keyring: SimpleKeyringHeader
    storage: 'observed' | 'unknown'
    compatibility: typeof kinds.direct | typeof kinds.unknown
  }> = [
    { keyring: 'v2', storage: 'observed', compatibility: kinds.direct },
    { keyring: 'unknown', storage: 'unknown', compatibility: kinds.unknown },
  ]
  for (const { keyring, storage, compatibility } of headers) {
    const inventory: SimpleLocalInventory = {
      kind: 'observed',
      generations: [
        {
          format: capabilities.direct,
          state: kinds.active,
          contents: kinds.vaultAndKeyring,
          migration: 'noKnownBlocker',
          keyring,
        },
      ],
    }
    const report = simple_release_compatibility(catalogJson, inventory)
    const [copy] = report.groups
    expect(copy?.keyring).toBe(keyring)
    expect(copy?.keyringStorage.status).toBe(storage)
    expect(copy?.releases[0]?.status).toBe(compatibility)
  }
})
