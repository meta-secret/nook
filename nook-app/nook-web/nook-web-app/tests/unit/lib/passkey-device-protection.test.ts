import { describe, expect, it, vi } from 'vitest'
import { DeviceMode, NookVaultManager, type NookFailure } from '$app-wasm'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  PasskeyCeremonyFailure,
  PasskeyDeviceProtection,
  type DeviceProtectionSetup,
  type PasskeyCeremonyDiagnostic,
} from '$lib/auth/passkey-device-protection'
import { NookFailureFixture } from '../nook-failure-fixture'

describe('passkey failure presentation', () => {
  it('keeps the typed cause and action without exposing the exception or account', async () => {
    const manager = new NookVaultManager()
    try {
      const failure: NookFailure = {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'ceremonyNotAllowed' },
      }
      vi.spyOn(
        manager,
        'setup_device_protection_with_passkey_mode',
      ).mockRejectedValue(new NookFailureFixture(failure))
      const setup: DeviceProtectionSetup = {
        passkeyLabel: 'secret-label',
        deviceMode: DeviceMode.Standard,
      }
      const result = await new PasskeyDeviceProtection(manager).setup(setup)
      const rejection = result._unsafeUnwrapErr()
      expect(rejection.diagnostic).toEqual({ action: 'create', failure })
      expect(rejection.disposition).toBe('notAllowed')
      expect(rejection.translationKey).toBe(
        I18N_KEYS.DeviceProtectionPasskeyCreateNotAllowed,
      )
      expect(JSON.stringify(rejection)).not.toContain('secret')
    } finally {
      manager.free()
    }
  })

  it.each([
    ['unlock', I18N_KEYS.DeviceProtectionPasskeyUnlockFailed],
    ['recover', I18N_KEYS.DeviceProtectionPasskeyUseFailed],
    ['protectInvited', I18N_KEYS.DeviceProtectionPasskeyUseFailed],
    ['protectSeparate', I18N_KEYS.DeviceProtectionPasskeyUseFailed],
  ] as const)(
    'ignores marker text in a foreign %s failure',
    async (operation, key) => {
      const manager = new NookVaultManager()
      try {
        const spoof = new Error(
          'PASSKEY_UNAVAILABLE PASSKEY_CEREMONY_NOT_ALLOWED secret',
        )
        vi.spyOn(
          manager,
          'unlock_device_protection_with_passkey',
        ).mockRejectedValue(spoof)
        vi.spyOn(
          manager,
          'recover_device_protection_with_passkey',
        ).mockRejectedValue(spoof)
        vi.spyOn(
          manager,
          'setup_invited_device_with_passkey',
        ).mockRejectedValue(spoof)
        vi.spyOn(
          manager,
          'protect_separate_identity_with_passkey',
        ).mockRejectedValue(spoof)
        const result = await new PasskeyDeviceProtection(manager)[operation]()
        const rejection = result._unsafeUnwrapErr()
        expect(rejection.translationKey).toBe(key)
        expect(rejection.disposition).toBe('unchanged')
        expect(rejection.diagnostic.failure.kind).toBe('foreign')
        expect(JSON.stringify(rejection)).not.toContain('secret')
      } finally {
        manager.free()
      }
    },
  )

  it.each([
    ['127.0.0.1', I18N_KEYS.DeviceProtectionPasskeyBlockedLoopback],
    ['[::1]', I18N_KEYS.DeviceProtectionPasskeyBlockedLoopback],
    ['localhost', I18N_KEYS.DeviceProtectionPasskeyBlocked],
    ['127.example.com', I18N_KEYS.DeviceProtectionPasskeyBlocked],
    ['192.168.0.10', I18N_KEYS.DeviceProtectionPasskeyBlocked],
  ] as const)(
    'offers address guidance for a browser-blocked ceremony on %s',
    (hostname, key) => {
      vi.stubGlobal('location', new URL('http://' + hostname))
      try {
        for (const action of ['create', 'recover', 'unlock'] as const) {
          const input: PasskeyCeremonyDiagnostic = {
            action,
            failure: {
              kind: 'refusal',
              detail: { kind: 'passkey', detail: 'ceremonyBlocked' },
            },
          }
          const failure = new PasskeyCeremonyFailure(input)
          expect(failure.translationKey).toBe(key)
          expect(failure.disposition).toBe('unchanged')
          expect(JSON.stringify(failure)).not.toContain(hostname)
        }
      } finally {
        vi.unstubAllGlobals()
      }
    },
  )

  it.each(['prfUnavailable', 'unavailable'] as const)(
    'keeps passkey protection required for %s throughout setup, recovery and unlock',
    (detail) => {
      const failure: NookFailure = {
        kind: 'refusal',
        detail: { kind: 'passkey', detail },
      }
      for (const action of ['create', 'recover', 'unlock'] as const) {
        const input: PasskeyCeremonyDiagnostic = { action, failure }
        const refusal = new PasskeyCeremonyFailure(input)
        expect(refusal.disposition).toBe('unchanged')
        expect(refusal.translationKey).toBe(
          I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
        )
      }
    },
  )
})
