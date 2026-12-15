import type { KeyringControlSnapshot, StorageProvider } from '$app-wasm'
import { ProviderRowFixture } from '../provider-fixtures'

export const KEYRING = 'Personal'

export function cloudMount(): StorageProvider {
  return {
    ...ProviderRowFixture.github(ProviderRowFixture.unscoped('github-1')),
    label: 'GitHub',
  }
}

export function snapshot(
  standing: KeyringControlSnapshot['standing'],
): KeyringControlSnapshot {
  return {
    keyringId: 'idn_test',
    keyringLabel: KEYRING,
    standing,
    members: [],
    devices: [],
    deviceCount: 0,
    creation: { state: 'Unavailable' },
    extensionOnThisDevice: 'notJoined',
    joinRequests: [],
    vaults: [],
    mounts: [],
    recoveryPassphrases: [],
  }
}
