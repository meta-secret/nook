import { err, ok, type Result } from 'neverthrow'
import { beforeEach, describe, expect, test, vi } from 'vitest'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

const createPasskeyProtection = vi.hoisted(() => vi.fn())
const authorizePasskeyProtection = vi.hoisted(() => vi.fn())
const protectInvitedDevice = vi.hoisted(() => vi.fn())
const recoverPasskeyProtection = vi.hoisted(() => vi.fn())

vi.mock('$lib/auth/passkey-device-protection', async (importOriginal) => {
  const actual =
    await importOriginal<typeof import('$lib/auth/passkey-device-protection')>()
  return {
    ...actual,
    setupDeviceProtection: createPasskeyProtection,
    unlockDeviceProtection: authorizePasskeyProtection,
    recoverDeviceProtectionWithPasskey: recoverPasskeyProtection,
    setupInvitedDeviceWithPasskey: protectInvitedDevice,
  }
})

vi.mock('$lib/runtime/log', () => ({
  browserLogRuntime: {
    createLogger: () => ({ warn: vi.fn(), warnWithContext: vi.fn() }),
  },
}))

import { DeviceMode, DeviceProtectionStatus, NookVaultManager } from '$app-wasm'
import {
  PasskeyCeremonyAction,
  PasskeyCeremonyFailure,
  PasskeyDeviceProtectionSuccess,
  sanitizedPasskeyCeremonyData,
  type PasskeyCeremonyFailureInput,
} from '$lib/auth/passkey-device-protection'
import {
  VaultStorageFailure,
  VaultStorageFailureKind,
} from '$lib/runtime/storage-failure'
import { VaultState } from '$lib/vault.svelte'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
  DeviceProtectionLockOutcome,
} from '$lib/vault/device-protection.svelte'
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
    DeviceProtectionStatus.PinSetup,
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
      err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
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

  test('offers PIN setup when passkey capability is unavailable', async () => {
    const state = DeviceProtectionTestState.create()
    const failureInput: PasskeyCeremonyFailureInput = {
      action: PasskeyCeremonyAction.Create,
      diagnostic: sanitizedPasskeyCeremonyData(
        new Error('PASSKEY_PRF_UNAVAILABLE'),
      ),
    }
    createPasskeyProtection.mockReturnValue(
      err(new PasskeyCeremonyFailure(failureInput)),
    )

    await new DeviceProtectionActions(state).setupDeviceProtection({
      passkeyLabel: 'Primary passkey',
      deviceMode: DeviceMode.Standard,
      initializeSession: true,
    })

    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.PinSetup)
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
    const diagnostic = sanitizedPasskeyCeremonyData(
      new DOMException('Cancelled', 'NotAllowedError'),
    )
    resolveAuthorization(
      err(
        new PasskeyCeremonyFailure({
          action: PasskeyCeremonyAction.Unlock,
          diagnostic,
        }),
      ),
    )
    expect(await unlocking).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(state.deviceProtectionStatus).not.toBe(
      DeviceProtectionStatus.Unlocked,
    )
  })

  test('failed initialization never reports readiness after successful authorization', async () => {
    const state = DeviceProtectionTestState.create(
      err(new VaultStorageFailure(VaultStorageFailureKind.OperationFailed)),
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
    recoverPasskeyProtection.mockResolvedValue(
      err(
        new PasskeyCeremonyFailure({
          action: PasskeyCeremonyAction.Recover,
          diagnostic: sanitizedPasskeyCeremonyData(
            new Error('PASSKEY_CEREMONY_NOT_ALLOWED: NotAllowedError'),
          ),
        }),
      ),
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
    recoverPasskeyProtection.mockResolvedValue(
      err(
        new PasskeyCeremonyFailure({
          action: PasskeyCeremonyAction.Recover,
          diagnostic: sanitizedPasskeyCeremonyData(new Error('engine failed')),
        }),
      ),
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
