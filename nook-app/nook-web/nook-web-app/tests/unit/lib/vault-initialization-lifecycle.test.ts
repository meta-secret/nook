import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { ProviderSyncOutcome } from '$lib/vault/provider-sync.svelte'
import {
  afterEach,
  describe,
  expect,
  test,
  vi,
  type MockInstance,
} from 'vitest'
import { err, ok, type Result } from 'neverthrow'
import * as wasm from '$app-wasm'

vi.mock('$app-wasm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$app-wasm')>()),
  // Node's global is not a web_sys Window; retain the fixture's storage state.
  is_vault_session_locked: () => {
    const stored = sessionStorage.getItem('nook_vault_session_locked')
    return stored === '1' || stored === 'true'
  },
}))
import {
  DeviceProtectionStatus,
  DeviceProtectionDeviceModeState,
  NookClientRunModeUtil,
  NookActiveVaultSelectionState,
  NookLocalVaultUnlockState,
  NookRuntimeConfig,
  NookVaultManager,
} from '$app-wasm'
import { VaultState } from '$lib/vault.svelte'
import { DeviceProtectionLockOutcome } from '$lib/vault/device-protection.svelte'
import {
  VaultInitializationActions,
  shouldAutoAuthorizeE2e,
  type E2eAutoAuthorizationPolicy,
} from '$lib/vault/lifecycle'
import {
  NativeVaultStorageFailure,
  VaultStorageFailure,
} from '$lib/runtime/storage-failure'
import { TranslationMessage } from '$lib/vault/translation'
import { VaultManagerStartup } from '$lib/runtime/wasm-bootstrap'
import { activeVaultScope, unselectedVaultScope } from '$lib/auth/providers'
import { LocaleUpdateOutcome } from '$lib/vault/locale'

/** Only the native boundary is doubled; browser lifecycle is real. */
class VaultLifecycleFixture {
  readonly manager = new NookVaultManager()
  readonly state: VaultState
  readonly lifecycle: VaultInitializationActions
  readonly clearUnlockedSession: MockInstance<
    VaultState['clearUnlockedSession']
  >

  constructor() {
    const browserWindow = globalThis.window
    Reflect.deleteProperty(globalThis, 'window')
    try {
      this.state = new VaultState()
    } finally {
      Object.defineProperty(globalThis, 'window', {
        configurable: true,
        writable: true,
        value: browserWindow,
      })
    }
    this.lifecycle = new VaultInitializationActions(this.state)
    this.clearUnlockedSession = vi
      .spyOn(this.state, 'clearUnlockedSession')
      .mockImplementation(() => {})
    this.state.openManager(this.manager)
    this.state.isInitializing = false
    this.state.deviceProtectionStatus = DeviceProtectionStatus.Passkey
    this.state.deviceProtectionLockedStatus = DeviceProtectionStatus.Passkey
    vi.spyOn(this.manager, 'device_id', 'get').mockReturnValue('browser-device')
    vi.spyOn(this.manager, 'device_public_key', 'get').mockReturnValue(
      'browser-public-key',
    )
    vi.spyOn(this.state, 't').mockImplementation((request) =>
      new TranslationMessage(request).translationKey(),
    )
    vi.spyOn(this.state, 'enqueueStorage').mockImplementation((operation) =>
      this.enqueueStorage(operation),
    )
  }

  private async enqueueStorage<T, E>(
    operation: () => Result<T, E> | Promise<Result<T, E>>,
  ): Promise<Result<T, E | VaultStorageFailure>> {
    return operation()
  }

  prepareManagerStartup(): void {
    this.state.clearManager()
    vi.spyOn(VaultManagerStartup.prototype, 'open').mockResolvedValue(
      ok(this.manager),
    )
    vi.spyOn(this.state, 'updateLocale').mockResolvedValue(
      ok(LocaleUpdateOutcome.Updated),
    )
    vi.spyOn(this.state, 'refreshLocalVaultCatalog').mockResolvedValue(
      ok(this.state.localVaultCatalog),
    )
  }

  prepareAutomaticUnlock(status: DeviceProtectionStatus): void {
    this.state.runtimeConfig = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('production'),
      true,
    )
    sessionStorage.removeItem('nook_vault_session_locked')
    this.prepareManagerStartup()
    vi.spyOn(this.manager, 'device_protection_status').mockResolvedValue(status)
    vi.spyOn(this.manager, 'device_protection_device_mode').mockResolvedValue(
      DeviceProtectionDeviceModeState.Standard,
    )
  }

  preparePasskeyUnlock(): void {
    localStorage.removeItem('nook_e2e_manual_passkey')
    this.prepareAutomaticUnlock(DeviceProtectionStatus.Passkey)
    vi.spyOn(
      this.manager,
      'unlock_device_protection_with_passkey',
    ).mockImplementation(async () => {})
  }

  prepareHeldVaultRestart(
    selection: wasm.AuthProvidersSnapshot['activeVaultStoreId'],
  ) {
    this.prepareAutomaticUnlock(DeviceProtectionStatus.Unlocked)
    this.state.localVaults = ['first', 'selected'].map((storeId) => ({
      storeId,
      label: storeId,
      lastUnlockedAt: '',
      unlockState: NookLocalVaultUnlockState.Unlocked,
      display_label: () => storeId,
      free: vi.fn(),
      [Symbol.dispose]: vi.fn(),
    }))
    vi.spyOn(
      this.manager,
      'has_pending_sentinel_genesis_finalization',
    ).mockResolvedValue(false)
    vi.spyOn(
      this.manager,
      'load_auth_providers_with_local_row',
    ).mockResolvedValue({
      providers: [],
      activeVaultStoreId: selection,
    })
    this.state.localVaultPresent = true
    const persist = vi
      .spyOn(this.manager, 'save_auth_providers_snapshot')
      .mockResolvedValue()
    const select = vi.spyOn(wasm, 'set_active_vault').mockResolvedValue()
    const restore = vi
      .spyOn(this.manager, 'restore_active_vault_session')
      .mockResolvedValue(NookActiveVaultSelectionState.Selected)
    const fanOut = vi.spyOn(this.state, 'runFanOutSyncAfterLocalSave')
    const schedule = vi.spyOn(this.state, 'startVaultSync')
    const reset = vi.spyOn(this.manager, 'begin_vault_session')
    const load = vi.spyOn(this.state, 'loadDb').mockResolvedValue()
    const refresh = vi
      .spyOn(this.state, 'refreshDeviceState')
      .mockResolvedValue(ok(ProviderSyncOutcome.Synced))
    return { select, persist, restore, reset, load, refresh, fanOut, schedule }
  }

  observePersistedVaultLoad(): MockInstance<VaultState['loadDb']> {
    vi.spyOn(
      this.lifecycle,
      'continueInitializationAfterDeviceUnlock',
    ).mockImplementation(async () => {
      expect(this.state.isInitializing).toBe(true)
      return ok({
        deviceId: 'persisted-device',
        devicePublicKey: 'persisted-public-key',
      })
    })
    const loadDb = vi
      .spyOn(this.state, 'loadDb')
      .mockImplementation(async () => {
        expect(this.state.isInitializing).toBe(false)
        expect(this.state.deviceAuthorizationInProgress).toBe(false)
        this.state.isAuthenticated = true
      })
    vi.spyOn(this.state, 'runFanOutSyncAfterLocalSave').mockResolvedValue(
      ok({ publishedEventRecordCount: 0, outboxFlushes: [] }),
    )
    vi.spyOn(this.state, 'startVaultSync').mockImplementation(() => {})
    return loadDb
  }

  dispose(): void {
    this.state.clearManager()
    this.manager.free()
  }
}

afterEach(() => {
  sessionStorage.removeItem('nook_vault_session_locked')
  vi.restoreAllMocks()
})

describe('vault initialization lifecycle', () => {
  test.each([true, false])(
    'restores the selected held store before startup reads (auto-unlock %s)',
    async (automatic) => {
      const fixture = new VaultLifecycleFixture()
      try {
        const { select, persist, restore, reset, load, refresh } =
          fixture.prepareHeldVaultRestart(activeVaultScope('selected'))
        vi.spyOn(fixture.state, 'shouldAutoUnlock').mockReturnValue(automatic)
        await fixture.lifecycle.initOnce()
        expect(fixture.state.errorMsg).toBe('')
        expect(select).not.toHaveBeenCalled()
        expect(restore).toHaveBeenCalledBefore(persist)
        expect(restore).toHaveBeenCalledExactlyOnceWith('selected')
        expect(restore).toHaveBeenCalledBefore(automatic ? load : refresh)
        expect(reset).not.toHaveBeenCalled()
      } finally {
        fixture.dispose()
      }
    },
  )

  test.each([true, false])(
    'a catalog display default never starts a provider read (stale auth selection %s)',
    async (stale) => {
      const fixture = new VaultLifecycleFixture()
      try {
        const {
          restore,
          reset,
          load,
          refresh,
          persist,
          select,
          fanOut,
          schedule,
        } = fixture.prepareHeldVaultRestart(
          stale ? activeVaultScope('selected') : unselectedVaultScope(),
        )
        fixture.state.localVaultPresent = false
        vi.spyOn(fixture.state, 'shouldAutoUnlock').mockReturnValue(true)
        await fixture.lifecycle.initOnce()
        expect(fixture.state.errorMsg).toBe('')
        expect(restore).not.toHaveBeenCalled()
        expect(reset).not.toHaveBeenCalled()
        expect(fixture.state.hasActiveVaultStore).toBe(false)
        expect(select).not.toHaveBeenCalled()
        expect(persist).not.toHaveBeenCalled()
        expect(load).not.toHaveBeenCalled()
        expect(refresh).not.toHaveBeenCalled()
        expect(fanOut).not.toHaveBeenCalled()
        expect(schedule).not.toHaveBeenCalled()
      } finally {
        fixture.dispose()
      }
    },
  )

  test.each([true, false])(
    'a different keyring’s active vault stays unselected (auto-unlock %s)',
    async (automatic) => {
      const fixture = new VaultLifecycleFixture()
      try {
        const {
          restore,
          reset,
          load,
          refresh,
          persist,
          select,
          fanOut,
          schedule,
        } = fixture.prepareHeldVaultRestart(activeVaultScope('first'))
        vi.mocked(fixture.state.refreshLocalVaultCatalog).mockImplementation(
          async () => {
            fixture.state.openActiveVault('selected')
            return ok(fixture.state.localVaultCatalog)
          },
        )
        restore.mockResolvedValue(NookActiveVaultSelectionState.NotSelected)
        vi.spyOn(fixture.state, 'shouldAutoUnlock').mockReturnValue(automatic)
        await fixture.lifecycle.initOnce()
        expect(fixture.state.errorMsg).toBe('')
        expect(fixture.state.isInitializing).toBe(false)
        expect(fixture.state.hasActiveVaultStore).toBe(false)
        expect(restore).toHaveBeenCalledExactlyOnceWith('selected')
        expect(reset).not.toHaveBeenCalled()
        expect(select).not.toHaveBeenCalled()
        expect(persist).not.toHaveBeenCalled()
        expect(load).not.toHaveBeenCalled()
        expect(refresh).not.toHaveBeenCalled()
        expect(fanOut).not.toHaveBeenCalled()
        expect(schedule).not.toHaveBeenCalled()
      } finally {
        fixture.dispose()
      }
    },
  )

  test('a pending enrollment keeps its own selection even with another held vault', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const { restore, load, refresh } = fixture.prepareHeldVaultRestart(
        activeVaultScope('selected'),
      )
      fixture.state.pendingEnrollmentFromUrl = 'pending'
      vi.spyOn(wasm, 'has_active_local_vault').mockResolvedValue(true)
      await fixture.lifecycle.initOnce()
      expect(restore).not.toHaveBeenCalled()
      expect(load).not.toHaveBeenCalled()
      expect(refresh).not.toHaveBeenCalled()
      expect(fixture.state.enrollmentFromUrlPending).toBe(true)
    } finally {
      fixture.dispose()
    }
  })

  test('a replaced selection cannot publish the previous grant or start a provider read', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const { restore, persist, load, refresh } =
        fixture.prepareHeldVaultRestart(activeVaultScope('selected'))
      restore.mockImplementation(async () => {
        fixture.state.openActiveVault('first')
        return NookActiveVaultSelectionState.Selected
      })
      await fixture.lifecycle.initOnce()
      expect(restore).toHaveBeenCalledOnce()
      expect(fixture.state.errorMsg).not.toBe('')
      expect(persist).not.toHaveBeenCalled()
      expect(load).not.toHaveBeenCalled()
      expect(refresh).not.toHaveBeenCalled()
    } finally {
      fixture.dispose()
    }
  })

  test('a rejected store binding stops startup before any provider read', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const { restore, load, refresh } = fixture.prepareHeldVaultRestart(
        activeVaultScope('selected'),
      )
      restore.mockRejectedValue(new Error('selection changed'))
      await fixture.lifecycle.initOnce()
      expect(restore).toHaveBeenCalledOnce()
      expect(fixture.state.errorMsg).not.toBe('')
      expect(load).not.toHaveBeenCalled()
      expect(refresh).not.toHaveBeenCalled()
    } finally {
      fixture.dispose()
    }
  })
  test('keeps an explicitly locked website vault locked', () => {
    const fixture = new VaultLifecycleFixture()
    try {
      fixture.state.localVaultPresent = true
      sessionStorage.setItem('nook_vault_session_locked', 'true')
      expect(fixture.state.shouldAutoUnlock()).toBe(false)
      expect(fixture.state.errorMsg).toBe('')
    } finally {
      fixture.dispose()
    }
  })

  test('defers device synchronization until pending enrollment is admitted', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const synchronizationFailure = new NativeVaultStorageFailure(
        new Error('provider unavailable'),
      )
      fixture.state.deviceAuthorizationInProgress = true
      fixture.state.pendingEnrollmentFromUrl = 'pending-enrollment'
      vi.spyOn(
        fixture.manager,
        'has_pending_sentinel_genesis_finalization',
      ).mockResolvedValue(false)
      vi.spyOn(fixture.state, 'loadProviders').mockResolvedValue(
        ok({ providers: [], activeVaultStoreId: unselectedVaultScope() }),
      )
      vi.spyOn(fixture.state, 'refreshLocalVaultCatalog').mockResolvedValue(
        ok(fixture.state.localVaultCatalog),
      )
      const refreshDeviceState = vi
        .spyOn(fixture.state, 'refreshDeviceState')
        .mockResolvedValue(err(synchronizationFailure))

      const continued =
        await fixture.lifecycle.continueInitializationAfterDeviceUnlock()

      expect(continued.isOk()).toBe(true)
      expect(
        continued.match(
          (snapshot) => snapshot,
          (failure) => failure,
        ),
      ).toEqual({
        deviceId: fixture.state.deviceId,
        devicePublicKey: fixture.state.devicePublicKey,
      })
      expect(refreshDeviceState).not.toHaveBeenCalled()
      expect(fixture.state.enrollmentFromUrlPending).toBe(true)
      expect(fixture.state.prefillEnrollmentCode).toBe('pending-enrollment')
    } finally {
      fixture.dispose()
    }
  })

  test('exposes recovery when persisted protection status cannot be read', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      fixture.prepareManagerStartup()
      vi.spyOn(fixture.manager, 'device_protection_status').mockRejectedValue(
        new Error('identity directory cannot be read'),
      )

      await fixture.lifecycle.initOnce()

      expect(fixture.state.deviceProtectionStatus).toBe(
        DeviceProtectionStatus.Error,
      )
      expect(fixture.state.errorMsg).toBe(
        new NativeVaultStorageFailure(
          new Error('identity directory cannot be read'),
        ).translationKey,
      )
    } finally {
      fixture.dispose()
    }
  })

  test('auto-unlocks a persisted local vault only after initialization is ready', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      fixture.state.localVaultPresent = true
      fixture.prepareAutomaticUnlock(DeviceProtectionStatus.Unlocked)
      const loadDb = fixture.observePersistedVaultLoad()

      await fixture.lifecycle.initOnce()

      expect(fixture.state.errorMsg).toBe('')
      expect(fixture.state.isInitializing).toBe(false)
      expect(loadDb).toHaveBeenCalledOnce()
      expect(fixture.state.isAuthenticated).toBe(true)
    } finally {
      fixture.dispose()
    }
  })

  test.each([
    ok(ProviderSyncOutcome.Synced),
    err(new NativeVaultStorageFailure(new Error('provider unavailable'))),
  ])(
    'keeps vault selection gated until the startup device refresh settles (%#)',
    async (result) => {
      const fixture = new VaultLifecycleFixture()
      try {
        fixture.state.localVaultPresent = true
        fixture.prepareAutomaticUnlock(DeviceProtectionStatus.Unlocked)
        const loadDb = fixture.observePersistedVaultLoad()
        vi.spyOn(fixture.state, 'shouldAutoUnlock').mockReturnValue(false)
        let busyDuringRefresh = false
        vi.spyOn(fixture.state, 'refreshDeviceState').mockImplementation(
          async () => {
            await Promise.resolve()
            busyDuringRefresh = fixture.state.isInitializing
            return result
          },
        )
        await fixture.lifecycle.initOnce()
        expect(busyDuringRefresh).toBe(true)
        expect(fixture.state.isInitializing).toBe(false)
        expect(fixture.state.errorMsg).toBe(
          result.isErr() ? result.error.translationKey : '',
        )
        expect(loadDb).not.toHaveBeenCalled()
      } finally {
        fixture.dispose()
      }
    },
  )

  test('defers website unlock while an invite link waits to be admitted', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      fixture.state.localVaultPresent = true
      fixture.state.pendingEnrollmentFromUrl = 'pending-enrollment'
      const clearEnrollmentUrl = vi.spyOn(
        fixture.state,
        'clearPendingEnrollmentFromUrl',
      )
      vi.spyOn(fixture.state, 'refreshDeviceState').mockResolvedValue(
        ok(ProviderSyncOutcome.Synced),
      )
      fixture.prepareAutomaticUnlock(DeviceProtectionStatus.Unlocked)
      const loadDb = fixture.observePersistedVaultLoad()

      await fixture.lifecycle.initOnce()

      expect(fixture.state.errorMsg).toBe('')
      expect(fixture.state.isInitializing).toBe(false)
      expect(loadDb).not.toHaveBeenCalled()
      expect(fixture.state.isAuthenticated).toBe(false)
      expect(fixture.state.enrollmentFromUrlPending).toBe(true)
      expect(fixture.state.prefillEnrollmentCode).toBe('pending-enrollment')
      expect(clearEnrollmentUrl).toHaveBeenCalledOnce()
    } finally {
      fixture.dispose()
    }
  })

  test('relocks automatic authorization when typed initialization continuation fails', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const continuationFailure = new NativeVaultStorageFailure(
        new Error('provider unavailable'),
      )
      fixture.preparePasskeyUnlock()
      vi.spyOn(
        fixture.lifecycle,
        'continueInitializationAfterDeviceUnlock',
      ).mockResolvedValue(err(continuationFailure))
      const lockDeviceProtection = vi
        .spyOn(fixture.state, 'lockDeviceProtection')
        .mockResolvedValue(ok(DeviceProtectionLockOutcome.Locked))

      const loadDb = vi.spyOn(fixture.state, 'loadDb')
      await fixture.lifecycle.initOnce()
      expect(loadDb).not.toHaveBeenCalled()
      expect(fixture.state.isInitializing).toBe(false)

      expect(lockDeviceProtection).toHaveBeenCalledOnce()
      expect(fixture.state.deviceProtectionStatus).not.toBe(
        DeviceProtectionStatus.Unlocked,
      )
      expect(fixture.state.errorMsg).toBe(continuationFailure.translationKey)
      expect(fixture.state.deviceAuthorizationInProgress).toBe(false)
    } finally {
      fixture.dispose()
    }
  })

  test('relocks and shows translated engine guidance without exposing the thrown message', async () => {
    const fixture = new VaultLifecycleFixture()
    try {
      const completionFailure = new Error('completion policy failed')
      fixture.preparePasskeyUnlock()
      vi.spyOn(
        fixture.lifecycle,
        'continueInitializationAfterDeviceUnlock',
      ).mockResolvedValue(
        ok({ deviceId: 'ready-device', devicePublicKey: 'ready-public-key' }),
      )
      vi.spyOn(fixture.state, 'shouldAutoUnlock').mockImplementation(() => {
        expect(fixture.state.isInitializing).toBe(false)
        throw completionFailure
      })
      const lockDeviceProtection = vi
        .spyOn(fixture.state, 'lockDeviceProtection')
        .mockImplementation(async () => {
          fixture.state.deviceProtectionStatus = DeviceProtectionStatus.Passkey
          return ok(DeviceProtectionLockOutcome.Locked)
        })

      const loadDb = vi.spyOn(fixture.state, 'loadDb')
      await fixture.lifecycle.initOnce()
      expect(loadDb).not.toHaveBeenCalled()
      expect(fixture.state.isInitializing).toBe(false)

      await vi.waitFor(() =>
        expect(lockDeviceProtection).toHaveBeenCalledOnce(),
      )
      expect(fixture.state.deviceProtectionStatus).not.toBe(
        DeviceProtectionStatus.Unlocked,
      )
      expect(fixture.state.errorMsg).toBe(
        fixture.state.t(I18N_KEYS.ErrorsEngineUnavailable),
      )
      expect(fixture.state.errorMsg).not.toContain(completionFailure.message)
      expect(fixture.state.isAuthenticated).toBe(false)
      expect(fixture.state.deviceAuthorizationInProgress).toBe(false)
    } finally {
      fixture.dispose()
    }
  })

  test('does not auto-authorize after an idle session lock', () => {
    const lockedPolicy: E2eAutoAuthorizationPolicy = {
      e2eExposeVault: true,
      manualPasskey: false,
      sessionLocked: true,
    }
    expect(shouldAutoAuthorizeE2e(lockedPolicy)).toBe(false)

    const unlockedPolicy: E2eAutoAuthorizationPolicy = {
      ...lockedPolicy,
      sessionLocked: false,
    }
    expect(shouldAutoAuthorizeE2e(unlockedPolicy)).toBe(true)
  })
})
