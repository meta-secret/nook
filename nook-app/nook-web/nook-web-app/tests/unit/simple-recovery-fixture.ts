import {
  simple_compatibility_kinds,
  type SimpleLocalInventory,
  type SimpleStartupCompatibility,
} from '$app-wasm'

/** A newer direct reader and an older verified upgrade destination. */
export class SimpleRecoveryFixture {
  static request(mount: string): SimpleStartupCompatibility {
    const reader = {
      tag: 'v5.0.0',
      path: '/releases/v5.0.0/',
      commit: 'a'.repeat(40),
      sourceSha256: 'ab'.repeat(32),
    }
    const upgrader = {
      tag: 'v4.0.0',
      path: '/releases/v4.0.0/',
      commit: 'b'.repeat(40),
      sourceSha256: 'bc'.repeat(32),
    }
    const kinds = simple_compatibility_kinds()
    const profile = {
      schemaVersion: 1,
      readerProfile: 'simple-browser-keyring-v2',
    }
    const catalog = {
      releases: [
        {
          ...reader,
          vaultCapabilityEvidence: reader,
          vaultCapabilities: {
            ...profile,
            direct: kinds.baseline,
            migrationSources: [],
          },
          vaultFormatLineage: [kinds.baseline],
        },
        {
          ...upgrader,
          vaultCapabilityEvidence: upgrader,
          vaultCapabilities: {
            ...profile,
            direct: kinds.isolated,
            migrationSources: [kinds.baseline],
          },
          vaultFormatLineage: [kinds.baseline, kinds.isolated],
        },
      ],
    }
    const inventory: SimpleLocalInventory = {
      kind: 'observed',
      generations: [
        {
          format: kinds.baseline,
          state: kinds.active,
          contents: kinds.vault,
          identityEvidence: 'absent',
          migration: 'noKnownBlocker',
          keyring: 'absent',
        },
        {
          format: kinds.isolated,
          state: 'missing',
          contents: 'none',
          identityEvidence: 'absent',
          migration: 'noKnownBlocker',
          keyring: 'absent',
        },
      ],
    }
    return {
      catalog_text: JSON.stringify(catalog),
      inventory,
      build_json: '',
      mount,
    }
  }
}
