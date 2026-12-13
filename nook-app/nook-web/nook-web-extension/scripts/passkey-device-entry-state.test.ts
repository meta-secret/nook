import { describe, expect, test } from 'bun:test'
import {
  classifyPasskeyDeviceEntrySurface,
  PasskeyDeviceEntrySurfaceKind,
  type PasskeyDeviceEntrySurfaceObservation,
} from '../e2e/helpers/passkey-device'

describe('passkey device popup entry state', () => {
  test('selects the passkey unlock surface after delayed popup hydration', () => {
    const observation: PasskeyDeviceEntrySurfaceObservation = {
      companionHomeVisible: false,
      passkeyUnlockVisible: true,
      initialSetupVisible: false,
    }

    expect(classifyPasskeyDeviceEntrySurface(observation)).toBe(
      PasskeyDeviceEntrySurfaceKind.PasskeyUnlock,
    )
  })

  test('selects the initial setup surface when no protected device exists', () => {
    const observation: PasskeyDeviceEntrySurfaceObservation = {
      companionHomeVisible: false,
      passkeyUnlockVisible: false,
      initialSetupVisible: true,
    }

    expect(classifyPasskeyDeviceEntrySurface(observation)).toBe(
      PasskeyDeviceEntrySurfaceKind.InitialSetup,
    )
  })

  test('does not select a surface when none is visible', () => {
    const observation: PasskeyDeviceEntrySurfaceObservation = {
      companionHomeVisible: false,
      passkeyUnlockVisible: false,
      initialSetupVisible: false,
    }

    expect(classifyPasskeyDeviceEntrySurface(observation)).toBe(
      PasskeyDeviceEntrySurfaceKind.Waiting,
    )
  })

  test('rejects an ambiguous popup state', () => {
    const observation: PasskeyDeviceEntrySurfaceObservation = {
      companionHomeVisible: true,
      passkeyUnlockVisible: true,
      initialSetupVisible: false,
    }

    expect(classifyPasskeyDeviceEntrySurface(observation)).toBe(
      PasskeyDeviceEntrySurfaceKind.Ambiguous,
    )
  })
})
