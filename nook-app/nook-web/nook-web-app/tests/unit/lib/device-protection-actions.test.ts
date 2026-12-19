import { err, ok, type Result } from 'neverthrow'
import { beforeEach, describe, expect, test, vi } from 'vitest'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'

const warnWithContext = vi.hoisted(() => vi.fn())
const prepareFirstDevice = vi.hoisted(() => vi.fn())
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
      prepareFirstDevice = prepareFirstDevice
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

import { DeviceProtectionStatus, NookVaultManager } from '$app-wasm'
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
  DevicePassphraseOperation,
  type DevicePassphraseRequest,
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

  test('discards a late passkey assertion after the welcome route closes', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const actions = new DeviceProtectionActions(state)
    const free = vi.fn()
    let current = true
    prepareFirstDevice.mockImplementationOnce(async () => {
      current = false
      return ok({ free })
    })
    const receive = vi.fn()
    const request: Parameters<typeof actions.prepareFirstDevice>[0] = {
      onPrepared: receive,
      isCurrent: () => current,
    }
    expect(await actions.prepareFirstDevice(request)).toBe(
      DeviceProtectionActionOutcome.Incomplete,
    )
    expect(receive).not.toHaveBeenCalled()
    expect(free).toHaveBeenCalledOnce()
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(state.isVerifying).toBe(false)
  })

  test.each(['before', 'during', 'initialization', 'never'])(
    'navigation %s first-device commit governs authorization',
    async (leave) => {
      const state = DeviceProtectionTestState.create()
      state.deviceProtectionStatus = DeviceProtectionStatus.Missing
      state.isInitializing = false
      const actions = new DeviceProtectionActions(state)
      const free = vi.fn()
      const manager = state.admitManager()._unsafeUnwrap()
      let current = true
      const commit = vi
        .spyOn(manager, 'commit_first_device')
        .mockImplementation(async () => {
          if (leave === 'during') current = false
        })
      prepareFirstDevice.mockResolvedValueOnce(ok({ free }))
      const handles: import('$app-wasm').NookPendingFirstDevice[] = []
      const request: Parameters<typeof actions.prepareFirstDevice>[0] = {
        onPrepared: (handle) => handles.push(handle),
        isCurrent: () => current,
      }
      expect(await actions.prepareFirstDevice(request)).toBe(
        DeviceProtectionActionOutcome.Ready,
      )
      expect(
        state.continueInitializationAfterDeviceUnlock,
      ).not.toHaveBeenCalled()
      expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
      expect(commit).not.toHaveBeenCalled()
      const [handle] = handles
      if (!handle) throw new Error('missing pending handle')
      current = leave !== 'before'
      if (leave === 'initialization') {
        vi.mocked(
          state.continueInitializationAfterDeviceUnlock,
        ).mockImplementationOnce(async () => {
          state.sessionEpoch += 1
          return ok({ deviceId: 'device-1', devicePublicKey: 'public-key-1' })
        })
      }
      const submission: Parameters<typeof actions.commitFirstDevice>[0] = {
        pending: handle,
        isCurrent: () => current,
      }
      expect(await actions.commitFirstDevice(submission)).toBe(
        leave === 'never'
          ? DeviceProtectionActionOutcome.Ready
          : DeviceProtectionActionOutcome.Incomplete,
      )
      expect(commit).toHaveBeenCalledTimes(leave === 'before' ? 0 : 1)
      expect(free).toHaveBeenCalledTimes(leave === 'before' ? 1 : 0)
      expect(state.lockDeviceProtection).toHaveBeenCalledTimes(
        leave === 'during' || leave === 'initialization' ? 1 : 0,
      )
      expect(
        state.continueInitializationAfterDeviceUnlock,
      ).toHaveBeenCalledTimes(
        leave === 'never' || leave === 'initialization' ? 1 : 0,
      )
      expect(state.deviceProtectionStatus).toBe(
        leave === 'never'
          ? DeviceProtectionStatus.Unlocked
          : DeviceProtectionStatus.Missing,
      )
    },
  )

  test('busy setup releases the generated handle before WASM submission', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const actions = new DeviceProtectionActions(state)
    const setup = (await actions.beginDevicePassphrase())._unsafeUnwrap()
    const free = vi.spyOn(setup, 'free')
    const request: DevicePassphraseRequest = {
      operation: DevicePassphraseOperation.Enroll,
      setup,
      pin: 'invalid confirmation',
      initializeSession: true,
    }
    state.isVerifying = true
    expect(await actions.authorizeDevicePassphrase(request)).toBe(
      DeviceProtectionActionOutcome.Incomplete,
    )
    expect(free).toHaveBeenCalledOnce()
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })

  test('mismatched confirmation consumes the setup once inside WASM', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const actions = new DeviceProtectionActions(state)
    const setup = (await actions.beginDevicePassphrase())._unsafeUnwrap()
    const free = vi.spyOn(setup, 'free')
    const request: DevicePassphraseRequest = {
      operation: DevicePassphraseOperation.Enroll,
      setup,
      pin: 'invalid confirmation',
      initializeSession: true,
    }
    expect(await actions.authorizeDevicePassphrase(request)).toBe(
      DeviceProtectionActionOutcome.Incomplete,
    )
    expect(free).not.toHaveBeenCalled()
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionDevicePassphraseSetupFailed,
    )
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
    expect(warnWithContext).not.toHaveBeenCalled()
  })

  test('unlocking with words keeps that method for the next lock', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.DevicePassphrase
    const manager = new NookVaultManager()
    state.openManager(manager)
    const unlock = vi
      .spyOn(manager, 'unlock_device_protection_with_device_passphrase')
      .mockResolvedValue()
    const request: DevicePassphraseRequest = {
      operation: DevicePassphraseOperation.Unlock,
      pin: 'test input',
      initializeSession: true,
    }
    const result = await new DeviceProtectionActions(
      state,
    ).authorizeDevicePassphrase(request)
    expect(result).toBe(DeviceProtectionActionOutcome.Ready)
    expect(unlock).toHaveBeenCalledOnce()
    expect(state.deviceProtectionLockedStatus).toBe(
      DeviceProtectionStatus.DevicePassphrase,
    )
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
    expect(state.continueInitializationAfterDeviceUnlock).toHaveBeenCalledOnce()
    expect(authorizePasskeyProtection).not.toHaveBeenCalled()
  })

  test('rejected words stay locked without diagnostics or another ceremony', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.DevicePassphrase
    const manager = new NookVaultManager()
    state.openManager(manager)
    vi.spyOn(
      manager,
      'unlock_device_protection_with_device_passphrase',
    ).mockRejectedValue(new Error('sensitive failure'))
    const request: DevicePassphraseRequest = {
      operation: DevicePassphraseOperation.Unlock,
      pin: 'invalid',
      initializeSession: true,
    }
    const result = await new DeviceProtectionActions(
      state,
    ).authorizeDevicePassphrase(request)
    expect(result).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(state.deviceProtectionStatus).toBe(
      DeviceProtectionStatus.DevicePassphrase,
    )
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionDevicePassphraseUnlockFailed,
    )
    expect(state.isVerifying).toBe(false)
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(authorizePasskeyProtection).not.toHaveBeenCalled()
    expect(warnWithContext).not.toHaveBeenCalled()
  })

  test.each([
    'setupInvitedDeviceWithPasskey',
    'setupLocalDeviceWithPasskey',
  ] as const)(
    '%s protects an independent browser key without recovering a member',
    async (action) => {
      const state = DeviceProtectionTestState.create()
      state.deviceProtectionStatus = DeviceProtectionStatus.Missing
      protectInvitedDevice.mockResolvedValue(
        ok(PasskeyDeviceProtectionSuccess.Configured),
      )
      const outcome = await new DeviceProtectionActions(state)[action]()
      expect(outcome).toBe(DeviceProtectionActionOutcome.Ready)
      expect(protectInvitedDevice).toHaveBeenCalledOnce()
      expect(recoverPasskeyProtection).not.toHaveBeenCalled()
      expect(createPasskeyProtection).not.toHaveBeenCalled()
      expect(
        state.continueInitializationAfterDeviceUnlock,
      ).toHaveBeenCalledOnce()
      expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Unlocked)
      expect(state.isVerifying).toBe(false)
    },
  )

  test.each([
    DeviceProtectionStatus.Passkey,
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
      initializeSession: true,
    })

    expect(createPasskeyProtection).toHaveBeenCalledExactlyOnceWith({
      passkeyLabel: I18N_KEYS.DeviceProtectionPasskeyDefaultLabel,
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
      initializeSession: true,
    })
    await Promise.resolve()

    expect(state.lockDeviceProtection).toHaveBeenCalledOnce()
    expect(state.deviceProtectionStatus).not.toBe(
      DeviceProtectionStatus.Unlocked,
    )
  })

  test('only welcome registration turns a refused creation into a retry choice', async () => {
    const state = DeviceProtectionTestState.create()
    state.deviceProtectionStatus = DeviceProtectionStatus.Missing
    const actions = new DeviceProtectionActions(state)
    createPasskeyProtection.mockReturnValue(
      err(
        new PasskeyCeremonyFailure({
          action: 'create',
          failure: {
            kind: 'refusal',
            detail: { kind: 'passkey', detail: 'ceremonyNotAllowed' },
          },
        }),
      ),
    )
    const request = {
      initializeSession: true,
    }
    expect(
      await actions.setupDeviceProtection({
        ...request,
        welcomeRegistration: true,
      }),
    ).toBe(DeviceProtectionActionOutcome.RegistrationIncomplete)
    expect(state.errorMsg).toBe('')
    expect(await actions.setupDeviceProtection(request)).toBe(
      DeviceProtectionActionOutcome.Incomplete,
    )
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionPasskeyCreateNotAllowed,
    )
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(recoverPasskeyProtection).not.toHaveBeenCalled()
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
      I18N_KEYS.DeviceProtectionPasskeyDefaultLabel,
    )
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
  })

  test('an unavailable PRF keeps the device locked without starting a new ceremony', async () => {
    const state = DeviceProtectionTestState.create()
    const diagnostic: PasskeyCeremonyDiagnostic = {
      action: 'unlock',
      failure: {
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'prfUnavailable' },
      },
    }
    authorizePasskeyProtection.mockResolvedValue(
      err(new PasskeyCeremonyFailure(diagnostic)),
    )
    const request: Parameters<
      DeviceProtectionActions['unlockDeviceProtection']
    >[0] = { initializeSession: true }
    const outcome = await new DeviceProtectionActions(
      state,
    ).unlockDeviceProtection(request)
    expect(outcome).toBe(DeviceProtectionActionOutcome.Incomplete)
    expect(authorizePasskeyProtection).toHaveBeenCalledOnce()
    expect(createPasskeyProtection).not.toHaveBeenCalled()
    expect(recoverPasskeyProtection).not.toHaveBeenCalled()
    expect(state.deviceProtectionStatus).toBe(DeviceProtectionStatus.Passkey)
    expect(state.errorMsg).toBe(
      I18N_KEYS.DeviceProtectionPasskeyUnlockUnavailable,
    )
    expect(state.continueInitializationAfterDeviceUnlock).not.toHaveBeenCalled()
    expect(warnWithContext).toHaveBeenCalledExactlyOnceWith({
      message: 'passkey ceremony did not complete',
      serializedContext: JSON.stringify(diagnostic),
    })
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
