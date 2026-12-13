import type { ProviderKeyringDetails } from '$app-wasm'

export class KeyringDetailsFixture {
  static unavailable(): ProviderKeyringDetails {
    return {
      site: { state: 'Unrecorded' },
      created_at: { state: 'unreported' },
      devices: { state: 'Unavailable' },
      vaults: [],
    }
  }

  static unlocked(): Extract<
    ProviderKeyringDetails['devices'],
    { state: 'Listed' }
  > {
    const creator = { label: 'Office laptop', app_id: '0011223344556677' }
    const phone = { label: '', app_id: '8899aabbccddeeff' }
    return {
      state: 'Listed',
      creator,
      creator_device: { state: 'Observed', platform: 'mac-os' },
      devices: [creator, phone],
      registrations: [
        {
          store_id: 'store_othervault1',
          site: { state: 'Recorded', origin: 'https://nokey.sh' },
          registered_at: { state: 'reported', at: Date.UTC(2025, 2, 3) },
          registrar: { state: 'Member', member: phone },
          registrar_device: { state: 'Observed', platform: 'android' },
        },
      ],
    }
  }
}
