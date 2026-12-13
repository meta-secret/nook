import { err, ok, type Result } from 'neverthrow'
import { beforeEach, describe, expect, test, vi } from 'vitest'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

const warnWithContext = vi.hoisted(() => vi.fn())
const createPasskeyProtection = vi.hoisted(() => vi.fn())
const authorizePasskeyProtection = vi.hoisted(() => vi.fn())
const protectInvitedDevice = vi.hoisted(() => vi.fn())
const recoverPasskeyProtection = vi.hoisted(() => vi.fn())

vi.mock('$lib/auth/passkey-device-protection', async (importOriginal) => {
  const actual =
    await importOriginal<typeof import('$lib/auth/passkey-device-protection')>()
  return {
    ...actual,
    PasskeyDeviceProtection: class {
      setup = createPasskeyProtection
      unlock = authorizePasskeyProtection
      recover = recoverPasskeyProtection
      protectInvited = protectInvitedDevice
    },
  }
})

vi.mock('$lib/runtime/log', () => ({
  browserLogRuntime: {
    createLogger: () => ({
      warn: vi.fn(),
      warnWithContext,
      infoWithContext: vi.fn(),
    }),
  },
}))

import {
  DeviceMode,
  DeviceProtectionStatus,
  NookVaultManager,
  type NookFailure,
} from '$app-wasm'
import {
  PasskeyCeremonyFailure,
  PasskeyDeviceProtectionSuccess,
  type PasskeyCeremonyDiagnostic,
} from '$lib/auth/passkey-device-protection'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { VaultState } from '$lib/vault.svelte'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
  DeviceProtectionLockOutcome,
} from '$lib/vault/device-protection.svelte'
import { NookFailureFixture } from '../nook-failure-fixture'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import type { DeviceIdentityInitializationSnapshot } from '$lib/vault/action-contexts'

class DeviceProtectionTestState extends VaultState {
  override async enqueueStorage<Value, Failure>(
    operation: () => Result<Value, Failure> | Promise<Result<Value, Failure>>,
  ): Promise<Result<Value, Failure | VaultStorageFailure>> {
    return operation()
  }

  static create(
    initialization: Result<
      DeviceIdentityInitializationSnapshot,
      VaultStorageFailure
    > = ok({ deviceId: 'device-1', devicePublicKey: 'public-key-1' }),
  ): DeviceProtectionTestState {
    const state = VaultStateTestFixture.createFrom(DeviceProtectionTestState)
    state.openManager(new NookVaultManager())
    state.isVerifying = false
    state.isInitializing = true
    state.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    state.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
    vi.spyOn(
      state,
      'continueInitializationAfterDeviceUnlock',
    ).mockImplementation(async () => initialization)
    vi.spyOn(state, 'lockDeviceProtection').mockResolvedValue(
      ok(DeviceProtectionLockOutcome.Locked),
    )
    vi.spyOn(state, 't').mockImplementation((request) =>
      typeof request === 'string'
        ? request
        : 'key' in request && request.key
          ? request.key
          : 'translated',
    )
    return state
  }
}

describe('device protection actions', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    authorizePasskeyProtection.mockResolvedValue(
      ok(PasskeyDeviceProtectionSuccess.Unlocked),
    )
    createPasskeyProtection.mockReturnValue(
      ok(PasskeyDeviceProtectionSuccess.Configured),
    )
  })

  test('an invite can protect a new browser key with an existing passkey', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    protectInvitedDevice.mockResolvedValue(
      ok(PasskeyDeviceProtectionSuccess.Configured),
    )
    const outcome = await new DeviceProtectionActions(
      state,
    ).setupInvitedDeviceWithPasskey()
    expect(outcome).toBe(DeviceProtectionActionOutcome.Ready)
    expect(protectInvitedDevice).toHaveBeenCalledOnce()
    expect(recoverPasskeyProtection).not.toHaveBeenCalled()
    expect(createPasskeyProtection).not.toHaveBeenCalled()
    expect(state.continueInitializationAfterDeviceUnlock).toHaveBeenCalledOnce()
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
    expect(state.isVerifying).toBe(false)
  })

  test.each([
    DeviceProtectionStatus.Passkey,
    DeviceProtectionStatus.Pin,
    DeviceProtectionStatus.Plaintext,
    DeviceProtectionStatus.Loading,
    DeviceProtectionStatus.Error,
    DeviceProtectionStatus.Unlocked,
  ])(
    'new invited keys require an unconfigured browser (%s)',
    async (status) => {
      const state = DeviceProtectionTestState.create()
      state.deviceProtectionStatus = status
      const outcome = await new DeviceProtectionActions(
        state,
      ).setupInvitedDeviceWithPasskey()
      expect(outcome).toBe(DeviceProtectionActionOutcome.Incomplete)
      expect(protectInvitedDevice).not.toHaveBeenCalled()
      expect(
        state.continueInitializationAfterDeviceUnlock,
      ).not.toHaveBeenCalled()
      expect(state.deviceProtectionStatus).toBe(status)
    },
  )

  test('publishes unlocked state after passkey authorization and initialization', async () => {
    const state = DeviceProtectionTestState.create()

    await new DeviceProtectionActions(state).setupDeviceProtection({
      passkeyLabel: 'Primary passkey',
      deviceMode: DeviceMode.Standard,
      initializeSession: true,
    })

    expect(state.continueInitializationAfterDeviceUnlock).toHaveBeenCalledOnce()
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
    expect(state.lockDeviceProtection).not.toHaveBeenCalled()
  })

  test('relocks native identity when post-authorization initialization fails', async () => {
    const state = DeviceProtectionTestState.create(
      err(new NativeVaultStorageFailure(new Error('rejected'))),
    )

    await new DeviceProtectionActions(state).setupDeviceProtection({
      passkeyLabel: 'Primary passkey',
      deviceMode: DeviceMode.Standard,
      initializeSession: true,
    })
    await Promise.resolve()

    expect(state.lockDeviceProtection).toHaveBeenCalledOnce()
    expect(state.deviceProtectionStatus).not.toBe(
      DeviceProtectionStatus.Unlocked,
    )
  })

  test('keeps setup incomplete when passkey capability is unavailable', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const failureInput: PasskeyCeremonyDiagnostic = {
      action: 'create',
      failure: {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'prfUnavailable' },
      },
    }
    createPasskeyProtection.mockReturnValue(
      err(new PasskeyCeremonyFailure(failureInput)),
    )

    const request: Parameters<
      DeviceProtectionActions['setupDeviceProtection']
    >[0] = {
      passkeyLabel: 'Primary passkey',
      deviceMode: DeviceMode.Standard,
      initializeSession: true,
    }
    const outcome = await new DeviceProtectionActions(
      state,
    ).setupDeviceProtection(request)
    expect(outcome).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
    )
    expect(JSON.stringify(warnWithContext.mock.calls)).not.toContain(
      request.passkeyLabel,
    )
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })

  test('keeps a legacy PIN refusal private and leaves the device locked', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Pin
    const manager = state.admitManager()._unsafeUnwrap()
    const failure: NookFailure = {
      kind: 'crypto',
      detail: { kind: 'deviceKeyProtection', detail: 'pinTooShort' },
    }
    vi.spyOn(manager, 'unlock_pin_device_identity').mockRejectedValue(
      new NookFailureFixture(failure),
    )
    const request: Parameters<
      DeviceProtectionActions['unlockPinDeviceProtection']
    >[0] = {
      pin: '9562',
      initializeSession: true,
    }
    const outcome = await new DeviceProtectionActions(
      state,
    ).unlockPinDeviceProtection(request)
    expect(outcome).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Pin)
    expect(state.errorMsg).toBe(I18N_KEYS.DeviceProtectionPinSecurityNote)
    expect(warnWithContext).toHaveBeenCalledOnce()
    const logs = JSON.stringify(warnWithContext.mock.calls)
    expect(logs).toContain(I18N_KEYS.DeviceProtectionPinUnlockFailed)
    expect(logs).toContain('pinTooShort')
    expect(logs).not.toContain('9562')
    expect(logs).not.toContain('secret')
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })

  test('presents a typed PIN unlock failure without initializing', async () => {
    const unlockPinDeviceIdentity = vi.fn(async () => {
      throw new Error('native PIN failure')
    })
    const state = DeviceProtectionTestState.create()
    const manager = state.admitManager()
    if (manager.isErr()) expect.fail('test manager must be available')
    vi.spyOn(manager.value, 'unlock_pin_device_identity').mockImplementation(
      unlockPinDeviceIdentity,
    )

    await new DeviceProtectionActions(state).unlockPinDeviceProtection({
      pin: '000000',
      initializeSession: true,
    })

    expect(unlockPinDeviceIdentity).toHaveBeenCalledWith('000000')
    expect(state.errorMsg).toBe(I18N_KEYS.DeviceProtectionPinUnlockFailed)
    const logs = JSON.stringify(warnWithContext.mock.calls)
    expect(logs).toContain(I18N_KEYS.DeviceProtectionPinUnlockFailed)
    expect(logs).not.toContain('000000')
    expect(logs).not.toContain('native PIN failure')
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(state.deviceProtectionStatus).not.toBe(
      DeviceProtectionStatus.Unlocked,
    )
  })
  test('returns readiness after pending authorization despite a concurrent presentation error', async () => {
    let resolveAuthorization!: (
      result: Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>,
    ) => void
    const pending = new Promise<
      Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>
    >((resolve) => {
      resolveAuthorization = resolve
    })
    authorizePasskeyProtection.mockReturnValue(pending)
    const state = DeviceProtectionTestState.create()
    const unlocking = new DeviceProtectionActions(state).unlockDeviceProtection(
      { initializeSession: true },
    )
    state.errorMsg = 'concurrent presentation failed'
    resolveAuthorization(ok(PasskeyDeviceProtectionSuccess.Unlocked))
    expect(await unlocking).toBe(DeviceProtectionActionOutcome.Ready)
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
    expect(state.continueInitializationAfterDeviceUnlock).toHaveBeenCalledOnce()
  })

  test('cancelled pending authorization never reports readiness', async () => {
    let resolveAuthorization!: (
      result: Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>,
    ) => void
    const pending = new Promise<
      Result<PasskeyDeviceProtectionSuccess, PasskeyCeremonyFailure>
    >((resolve) => {
      resolveAuthorization = resolve
    })
    authorizePasskeyProtection.mockReturnValue(pending)
    const state = DeviceProtectionTestState.create()
    const unlocking = new DeviceProtectionActions(state).unlockDeviceProtection(
      { initializeSession: true },
    )
    const diagnostic: PasskeyCeremonyDiagnostic = {
      action: 'unlock',
      failure: {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'ceremonyNotAllowed' },
      },
    }
    resolveAuthorization(err(new PasskeyCeremonyFailure(diagnostic)))
    expect(await unlocking).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(state.deviceProtectionStatus).not.toBe(
      DeviceProtectionStatus.Unlocked,
    )
  })

  test('failed initialization never reports readiness after successful authorization', async () => {
    const state = DeviceProtectionTestState.create(
      err(new NativeVaultStorageFailure(new Error('rejected'))),
    )
    expect(
      await new DeviceProtectionActions(state).unlockDeviceProtection({
        initializeSession: true,
      }),
    ).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.lockDeviceProtection).toHaveBeenCalledOnce()
  })

  test('retains a storage failure when opening the authorized vault is interrupted', async () => {
    const state = DeviceProtectionTestState.create()
    const failure = new VaultStorageFailure(
      VaultStorageFailureKind.GenerationChanged,
    )
    vi.mocked(
      state.continueInitializationAfterDeviceUnlock,
    ).mockRejectedValueOnce(failure)
    const result = await new DeviceProtectionActions(
      state,
    ).unlockDeviceProtection({
      initializeSession: true,
    })
    expect(result).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.errorMsg).toBe(failure.translationKey)
    expect(state.lockDeviceProtection).toHaveBeenCalledOnce()
  })

  test('reports a passkey lookup the browser did not finish so the host can offer a choice', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const diagnostic: PasskeyCeremonyDiagnostic = {
      action: 'recover',
      failure: {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'ceremonyNotAllowed' },
      },
    }
    recoverPasskeyProtection.mockResolvedValue(
      err(new PasskeyCeremonyFailure(diagnostic)),
    )

    expect(
      await new DeviceProtectionActions(
        state,
      ).recoverDeviceProtectionWithPasskey(),
    ).toBe(DeviceProtectionActionOutcome.PasskeyNotAllowed)
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionPasskeyRecoveryNotAllowed,
    )
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })

  test('keeps other passkey lookup failures incomplete', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const diagnostic: PasskeyCeremonyDiagnostic = {
      action: 'recover',
      failure: {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'authenticatorFailed' },
      },
    }
    recoverPasskeyProtection.mockResolvedValue(
      err(new PasskeyCeremonyFailure(diagnostic)),
    )

    expect(
      await new DeviceProtectionActions(
        state,
      ).recoverDeviceProtectionWithPasskey(),
    ).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.errorMsg).toBe(I18N_KEYS.DeviceProtectionPasskeyUseFailed)
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })
})

describe('locking the device identity', () => {
  test('locks once engine work in flight settles', async () => {
    const state = VaultStateTestFixture.create()
    state.vaultPanelStoreId = 'store-before-lock'
    const manager = new NookVaultManager()
    state.openManager(manager)
    let attempts = 0
    vi.spyOn(manager, 'lock_device_identity').mockImplementation(() => {
      attempts += 1
      if (attempts === 1) {
        throw new Error('recursive use of an object detected')
      }
    })
    const settled = vi
      .spyOn(state, 'waitForStorageChain')
      .mockImplementation(async () => {
        expect(state.vaultPanelStoreId).toBe('')
        expect(state.deviceProtectionStatus).toBe(
          state.deviceProtectionLockedStatus,
        )
        state.vaultPanelStoreId = 'store-opened-while-locked'
        state.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
        state.deviceId = 'opening-device'
        state.devicePublicKey = 'opening-key'
      })

    const locked = await new DeviceProtectionActions(
      state,
    ).lockDeviceProtection()

    expect(settled).toHaveBeenCalledOnce()
    expect(attempts).toBe(2)
    expect(state.vaultPanelStoreId).toBe('store-opened-while-locked')
    expect(state.deviceProtectionStatus).toBe(
      state.deviceProtectionLockedStatus,
    )
    expect(state.deviceId).toBe('')
    expect(state.devicePublicKey).toBe('')
    expect(locked.isOk()).toBe(true)
  })

  test('closes the vault panel beside the card: Unlock starts from the card', async () => {
    const state = VaultStateTestFixture.create()
    state.vaultPanelStoreId = 'store-qwe'

    await new DeviceProtectionActions(state).lockDeviceProtection()

    expect(state.vaultPanelStoreId).toBe('')
  })
})
