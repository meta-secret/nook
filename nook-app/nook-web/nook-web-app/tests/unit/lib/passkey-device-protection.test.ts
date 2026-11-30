import { describe, expect, it, vi } from 'vitest'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  PasskeyCeremonyOutcome,
  PasskeyCeremonyAction,
  PasskeyCeremonyFailure,
  type PasskeyCeremonyFailureInput,
  PasskeyFallback,
  passkeyCeremonyOutcome,
  sanitizedPasskeyCeremonyData,
} from '$lib/auth/passkey-device-protection'

describe('passkeyCeremonyOutcome', () => {
  it('classifies typed PASSKEY_* failures', () => {
    expect(
      passkeyCeremonyOutcome(new Error('PASSKEY_UNAVAILABLE: no provider')),
    ).toBe(PasskeyCeremonyOutcome.PasskeyUnavailable)
    expect(
      passkeyCeremonyOutcome(new Error('PASSKEY_PRF_UNAVAILABLE: missing')),
    ).toBe(PasskeyCeremonyOutcome.PrfUnavailable)
    expect(
      passkeyCeremonyOutcome(
        new Error('PASSKEY_CEREMONY_NOT_ALLOWED: cancelled'),
      ),
    ).toBe(PasskeyCeremonyOutcome.CeremonyNotAllowed)
  })

  it('defaults unknown failures to passkey_ceremony_failed', () => {
    expect(passkeyCeremonyOutcome(new Error('boom'))).toBe(
      PasskeyCeremonyOutcome.CeremonyFailed,
    )
  })
})

describe('sanitizedPasskeyCeremonyData', () => {
  it('keeps only outcome and safe DOMException names', () => {
    const named = new Error(
      'Passkey create ceremony failed (SecurityError: This is an invalid domain.).',
    )
    named.name = 'Error'
    expect(sanitizedPasskeyCeremonyData(named)).toEqual({
      outcome: PasskeyCeremonyOutcome.CeremonyFailed,
      errorName: 'SecurityError',
    })

    const unavailable = new Error('PASSKEY_UNAVAILABLE: missing API')
    expect(sanitizedPasskeyCeremonyData(unavailable)).toEqual({
      outcome: PasskeyCeremonyOutcome.PasskeyUnavailable,
    })
  })

  it('does not forward raw error messages', () => {
    const data = sanitizedPasskeyCeremonyData(
      new Error('secret token=abc PASSKEY_UNAVAILABLE'),
    )
    expect(JSON.stringify(data)).not.toContain('secret')
    expect(JSON.stringify(data)).not.toContain('token=abc')
    expect(data.outcome).toBe(PasskeyCeremonyOutcome.PasskeyUnavailable)
  })
})

describe('passkey failure presentation', () => {
  it.each([
    [
      PasskeyCeremonyAction.Create,
      I18N_KEYS.DeviceProtectionPasskeyCreateFailed,
    ],
    [PasskeyCeremonyAction.Recover, I18N_KEYS.DeviceProtectionPasskeyUseFailed],
    [
      PasskeyCeremonyAction.Unlock,
      I18N_KEYS.DeviceProtectionPasskeyUnlockFailed,
    ],
  ] as const)(
    'identifies an unclassified %s failure without guessing its cause',
    (action, key) => {
      const input: PasskeyCeremonyFailureInput = {
        action,
        diagnostic: sanitizedPasskeyCeremonyData(
          new Error('Storage SecurityError'),
        ),
      }
      const failure = new PasskeyCeremonyFailure(input)
      expect(failure.translationKey).toBe(key)
      expect(failure.fallback).toBe(PasskeyFallback.Unchanged)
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
        for (const action of Object.values(PasskeyCeremonyAction)) {
          const input: PasskeyCeremonyFailureInput = {
            action,
            diagnostic: sanitizedPasskeyCeremonyData(
              new Error('PASSKEY_CEREMONY_BLOCKED'),
            ),
          }
          const failure = new PasskeyCeremonyFailure(input)
          expect(failure.translationKey).toBe(key)
          expect(failure.fallback).toBe(PasskeyFallback.Unchanged)
        }
      } finally {
        vi.unstubAllGlobals()
      }
    },
  )

  it('offers a PIN only for setup or recovery capability failures', () => {
    for (const action of [
      PasskeyCeremonyAction.Create,
      PasskeyCeremonyAction.Recover,
    ]) {
      const input: PasskeyCeremonyFailureInput = {
        action,
        diagnostic: sanitizedPasskeyCeremonyData(
          new Error('PASSKEY_PRF_UNAVAILABLE'),
        ),
      }
      const failure = new PasskeyCeremonyFailure(input)
      expect(failure.fallback).toBe(PasskeyFallback.OfferPin)
    }
    const unlockInput: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Unlock,
      diagnostic: sanitizedPasskeyCeremonyData(
        new Error('PASSKEY_PRF_UNAVAILABLE'),
      ),
    }
    const unlock = new PasskeyCeremonyFailure(unlockInput)
    expect(unlock.fallback).toBe(PasskeyFallback.Unchanged)
    expect(unlock.translationKey).toBe(
      I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
    )
  })

  it('keeps cancellation distinct and does not retain a native secret-bearing error', () => {
    const input: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Create,
      diagnostic: sanitizedPasskeyCeremonyData(
        new Error('PASSKEY_CEREMONY_NOT_ALLOWED secret=private'),
      ),
    }
    const failure = new PasskeyCeremonyFailure(input)
    expect(failure.fallback).toBe(PasskeyFallback.Unchanged)
    expect(failure.diagnostic.outcome).toBe(
      PasskeyCeremonyOutcome.CeremonyNotAllowed,
    )
    expect(JSON.stringify(failure)).not.toContain('private')
  })
})
