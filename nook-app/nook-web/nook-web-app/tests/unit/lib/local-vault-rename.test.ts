import { ok, type Result } from 'neverthrow'
import { Effect } from 'effect'
import {
  NookActiveVaultSelectionState,
  NookLocalVaultUnlockState,
} from '$app-wasm'
import { unselectedVaultScope } from '$lib/auth/providers'
import { ActiveVaultAuthSyncOutcome } from '$lib/vault/local-login'
import { I18N_KEYS } from '../../../../nook-web-shared/src/generated/i18n-keys'
import { beforeEach, describe, expect, test, vi } from 'vitest'

const wasmMocks = vi.hoisted(() => ({
  getActiveVaultSelection: vi.fn(),
  hasActiveLocalVault: vi.fn(),
  listLocalVaults: vi.fn(),
  prepareNewLocalVaultSlot: vi.fn(),
  setActiveVault: vi.fn(),
  setLocalVaultLabel: vi.fn(),
  setVaultSessionLocked: vi.fn(),
}))
const unlockPresentationRefresh = vi.hoisted(() =>
  vi.fn<() => Promise<Result<void, never>>>(),
)

vi.mock('$app-wasm', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$app-wasm')>()),
  get_active_vault_selection: wasmMocks.getActiveVaultSelection,
  has_active_local_vault: wasmMocks.hasActiveLocalVault,
  list_local_vaults: wasmMocks.listLocalVaults,
  prepare_new_local_vault_slot: wasmMocks.prepareNewLocalVaultSlot,
  set_active_vault: wasmMocks.setActiveVault,
  set_local_vault_label: wasmMocks.setLocalVaultLabel,
  set_vault_session_locked: wasmMocks.setVaultSessionLocked,
  NookVaultSwitchState: { Switch: 'Switch' },
  VaultRecoveryErrorKind: { Other: 'Other' },
  classify_vault_recovery_error: () => 'Other',
  provider_failure_cause: () => 'other',
}))

vi.mock('$lib/runtime/log', () => ({
  browserLogRuntime: {
    createLogger: () => ({
      debug: vi.fn(),
      info: vi.fn(),
      warn: vi.fn(),
    }),
  },
}))

vi.mock('$lib/vault/login-unlock-capabilities', () => ({
  LoginUnlockPresentation: class {
    async refresh() {
      return unlockPresentationRefresh()
    }
  },
}))

vi.mock('$lib/auth/providers', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$lib/auth/providers')>()),
  activeVaultScope: vi.fn(),
  AuthProviderPersistence: class {
    async save() {
      return ok()
    }
  },
}))
import { VaultLoginActions } from '$lib/vault/local-login'
import { NookVaultManager } from '$app-wasm'
import { LocalLoginPreparationState } from '$lib/vault/state/local-login-preparation-state'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import type { VaultState } from '$lib/vault.svelte'

describe('local vault catalog refresh during unlock', () => {
  test('keeps the current session for the same store and invalidates it on a switch back', async () => {
    const state = VaultStateTestFixture.create()
    const actions = new VaultLoginActions(state)
    state.openActiveVault('store-1')
    const original = state.activeVault
    const refresh = async (storeId: string) => {
      wasmMocks.listLocalVaults.mockResolvedValueOnce([])
      wasmMocks.hasActiveLocalVault.mockResolvedValueOnce(true)
      wasmMocks.getActiveVaultSelection.mockResolvedValueOnce({
        state: NookActiveVaultSelectionState.Selected,
        storeId,
        free: vi.fn(),
      })
      expect((await actions.refreshLocalVaultCatalog()).isOk()).toBe(true)
    }

    await refresh('store-1')
    expect(state.activeVault).toBe(original)
    await refresh('store-2')
    expect(state.activeVault).toMatchObject({ storeId: 'store-2' })
    await refresh('store-1')
    expect(state.activeVault).toMatchObject({ storeId: 'store-1' })
    expect(state.activeVault).not.toBe(original)

    const reopened = state.activeVault
    state.openActiveVault('store-1')
    expect(state.activeVault).not.toBe(reopened)
  })
})

describe('renameLocalVaultLabel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    wasmMocks.setLocalVaultLabel.mockImplementation(async () => {})
  })

  test('keeps a committed manager rename when catalog refresh fails', async () => {
    const setVaultName = vi.fn().mockImplementation(async () => {})
    wasmMocks.listLocalVaults.mockRejectedValue(
      new Error('catalog refresh failed'),
    )
    const state = VaultStateTestFixture.create()
    state.openActiveVault('store-1')
    state.localVaults = [
      {
        storeId: 'store-1',
        label: 'Old name',
        lastUnlockedAt: '',
        unlockState: NookLocalVaultUnlockState.NeverUnlocked,
        display_label: () => 'Old name',
        free: vi.fn(),
        [Symbol.dispose]: vi.fn(),
      },
    ]
    const manager = new NookVaultManager()
    vi.spyOn(manager, 'set_vault_name').mockImplementation(setVaultName)
    state.openManager(manager)
    state.admitManager = vi.fn(() => ok(manager))
    VaultStateTestFixture.runStorageImmediately(state)
    state.dismissSuccess = vi.fn()
    state.showSuccess = vi.fn()
    state.t = (request: Parameters<VaultState['t']>[0]) =>
      typeof request === 'string' ? request : request.key
    state.errorMsg = ''
    state.isVerifying = false

    await new VaultLoginActions(state).renameLocalVaultLabel({
      storeId: 'store-1',
      label: 'New name',
    })

    expect(wasmMocks.setLocalVaultLabel).toHaveBeenCalledOnce()
    expect(wasmMocks.setLocalVaultLabel).toHaveBeenCalledWith(
      'store-1',
      'New name',
    )
    expect(setVaultName).toHaveBeenCalledOnce()
    expect(setVaultName).toHaveBeenCalledWith('New name')
    expect(state.errorMsg).toBe(I18N_KEYS.AuthStorageSyncFailed)
    expect(state.isVerifying).toBe(false)
  })
})

describe('selectVaultForUnlock', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    wasmMocks.setActiveVault.mockImplementation(async () => {})
    wasmMocks.hasActiveLocalVault.mockResolvedValue(true)
    unlockPresentationRefresh.mockResolvedValue(ok())
  })

  test('prepares the selected vault without protected provider or identity access', async () => {
    const syncActiveVaultStoreIdToAuth = vi.fn(async () =>
      ok(ActiveVaultAuthSyncOutcome.Synchronized),
    )
    const reloadProvidersForActiveVault = vi.fn(async () =>
      ok({ providers: [], activeVaultStoreId: unselectedVaultScope() }),
    )
    const state = VaultStateTestFixture.create()
    state.clearManager()
    state.errorMsg = ''
    state.isVerifying = false
    state.localLoginPreparation = LocalLoginPreparationState.Idle
    state.localVaultPresent = true
    state.dismissSuccess = vi.fn()
    const openActiveVault = vi.fn()
    state.openActiveVault = openActiveVault
    state.syncActiveVaultStoreIdToAuth = syncActiveVaultStoreIdToAuth
    state.reloadProvidersForActiveVault = reloadProvidersForActiveVault

    const selected = await Effect.runPromise(
      Effect.result(
        new VaultLoginActions(state).selectVaultForUnlock({
          storeId: 'store-2',
        }),
      ),
    )

    expect(selected._tag).toBe('Success')
    expect(wasmMocks.setActiveVault).toHaveBeenCalledWith('store-2')
    expect(openActiveVault).toHaveBeenCalledWith('store-2')
    expect(syncActiveVaultStoreIdToAuth).not.toHaveBeenCalled()
    expect(reloadProvidersForActiveVault).not.toHaveBeenCalled()
    expect(unlockPresentationRefresh).not.toHaveBeenCalled()
  })

  test('starts the engine session on the selected vault', async () => {
    const state = VaultStateTestFixture.create()
    state.dismissSuccess = vi.fn()
    state.openActiveVault = vi.fn()
    const manager = new NookVaultManager()
    const beginVaultSession = vi
      .spyOn(manager, 'begin_vault_session')
      .mockImplementation(() => {})
    const resetVaultSession = vi.spyOn(manager, 'reset_vault_session')
    state.openManager(manager)
    state.admitManager = vi.fn(() => ok(manager))
    VaultStateTestFixture.runStorageImmediately(state)

    const selected = await Effect.runPromise(
      Effect.result(
        new VaultLoginActions(state).selectVaultForUnlock({
          storeId: 'store-2',
        }),
      ),
    )

    expect(selected._tag).toBe('Success')
    expect(beginVaultSession).toHaveBeenCalledExactlyOnceWith('store-2')
    expect(resetVaultSession).not.toHaveBeenCalled()
  })
})
