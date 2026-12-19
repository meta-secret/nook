import { NookVaultManager, type NookReplacementConflict } from '$app-wasm'
import VaultDialogs from '$lib/components/app/VaultDialogs.svelte'
import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { ok, type Result } from 'neverthrow'
import { tick, type ComponentProps } from 'svelte'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function conflict(...leaves: string[]): NookReplacementConflict {
  return {
    oldSecretId: 'original',
    candidateSecretIds: leaves,
    candidates: [],
    snapshot: vi.fn(() => conflict(...leaves)),
    free: vi.fn(),
    [Symbol.dispose]: vi.fn(),
  }
}

function mount(observed: NookReplacementConflict) {
  const vault = VaultStateTestFixture.create()
  const manager = new NookVaultManager()
  const managers = [manager]
  function switchManager() {
    const next = new NookVaultManager()
    managers.push(next)
    vault.openManager(next)
  }
  vault.openManager(manager)
  vault.openActiveVault('store')
  vault.isAuthenticated = true
  VaultStateTestFixture.runStorageImmediately(vault)
  const resolve = vi
    .spyOn(manager, 'resolve_projection_conflict')
    .mockResolvedValue()
  const publish = vi
    .spyOn(vault, 'runFanOutSyncAfterLocalSave')
    .mockResolvedValue(ok({ publishedEventRecordCount: 1, outboxFlushes: [] }))
  const success = vi.spyOn(vault, 'showSuccess').mockImplementation(() => {})
  vi.spyOn(vault, 'refreshSecretsFromSession').mockResolvedValue(
    ok({
      displayedSecretCount: 1,
      totalSecretCount: 1,
      pageOffset: 0,
      query: '',
    }),
  )
  vi.spyOn(manager, 'event_log_mode').mockReturnValue(true)
  const list = vi
    .spyOn(manager, 'list_projection_conflicts')
    .mockResolvedValue([])
  const security = vi
    .spyOn(manager, 'list_projection_security_conflicts')
    .mockResolvedValue([])
  const replace = (next: NookReplacementConflict) => {
    const snapshot: Parameters<typeof vault.replaceProjectionConflicts>[0] = {
      replacementConflicts: [next],
      securityConflicts: [],
    }
    vault.replaceProjectionConflicts(snapshot)
  }
  replace(observed)
  const props: ComponentProps<typeof VaultDialogs> = { vault }
  const view = render(VaultDialogs, props)
  const dispose = () => {
    view.unmount()
    vault.clearProjectionConflicts()
    vault.clearManager()
    for (const entry of managers) entry.free()
  }
  return {
    vault,
    resolve,
    publish,
    success,
    list,
    replace,
    view,
    dispose,
    switchManager,
    security,
  }
}

afterEach(() => vi.restoreAllMocks())

describe('secret conflict choices', () => {
  test('a single surviving branch still requires an explicit choice of the observed conflict', async () => {
    const observed = conflict('survivor')
    const owned = conflict('survivor')
    vi.mocked(observed.snapshot).mockReturnValueOnce(owned)
    const { view, resolve, publish, success, dispose } = mount(observed)
    try {
      const keep = view.getByRole('button', { name: 'Keep survivor' })
      const notice = view.getByRole('status')
      expect(notice.contains(keep)).toBe(true)
      expect(view.queryByRole('dialog')).toBeFalsy()
      expect(resolve).not.toHaveBeenCalled()
      expect(observed.snapshot).not.toHaveBeenCalled()
      await fireEvent.click(keep)
      await waitFor(() => expect(success).toHaveBeenCalledOnce())
      expect(resolve).toHaveBeenCalledExactlyOnceWith(owned, 'survivor')
      expect(publish).toHaveBeenCalledOnce()
      expect(view.queryByRole('button')).toBeFalsy()
    } finally {
      dispose()
    }
  })

  test('refreshing a sibling replaces the old controls even when the chosen leaf survives', async () => {
    const observed = conflict('retained', 'old')
    const next = conflict('retained', 'successor')
    const { view, replace, resolve, dispose } = mount(observed)
    try {
      const previous = view.getByRole('button', { name: 'Keep retained' })
      replace(next)
      await tick()
      expect(previous.isConnected).toBe(false)
      expect(view.queryByRole('button', { name: 'Keep old' })).toBeFalsy()
      expect(resolve).not.toHaveBeenCalled()
      await fireEvent.click(
        view.getByRole('button', { name: 'Keep successor' }),
      )
      await waitFor(() => expect(resolve).toHaveBeenCalledOnce())
      expect(next.snapshot).toHaveBeenCalledOnce()
      expect(resolve.mock.calls[0]?.[1]).toBe('successor')
    } finally {
      dispose()
    }
  })

  test.each(['conflict', 'session', 'vault', 'manager'])(
    'a queued choice cannot write after the %s changes',
    async (kind) => {
      const observed = conflict('retained', 'old')
      const {
        vault,
        replace,
        resolve,
        publish,
        success,
        dispose,
        switchManager,
      } = mount(observed)
      try {
        vault.enqueueStorage = async <T, E>(
          operation: () => Result<T, E> | Promise<Result<T, E>>,
        ) => {
          if (kind === 'conflict') replace(conflict('retained', 'new'))
          if (kind === 'session') vault.sessionEpoch++
          if (kind === 'manager') switchManager()
          if (kind === 'vault') vault.openActiveVault('other-store')
          return operation()
        }
        const choice: Parameters<typeof vault.resolveReplacementConflict>[0] = {
          observed,
          chosenSecretId: 'retained',
        }
        await vault.resolveReplacementConflict(choice)
        expect(resolve).not.toHaveBeenCalled()
        expect(observed.snapshot).not.toHaveBeenCalled()
        expect(success).not.toHaveBeenCalled()
        expect(publish).not.toHaveBeenCalled()
        expect(vault.isSaving).toBe(false)
      } finally {
        dispose()
      }
    },
  )

  test.each(['session', 'manager'])(
    'a late projection cannot install stale handles in the next %s',
    async (kind) => {
      const observed = conflict('retained')
      const next = conflict('new')
      const stale = conflict('late')
      const { vault, list, replace, dispose, switchManager, security } =
        mount(observed)
      try {
        list.mockImplementationOnce(async () => {
          if (kind === 'session') vault.sessionEpoch++
          else switchManager()
          replace(next)
          return [stale]
        })
        expect((await vault.refreshReplacementConflicts()).isErr()).toBe(true)
        expect(stale.free).toHaveBeenCalledOnce()
        expect(security).not.toHaveBeenCalled()
        expect(vault.replacementConflicts[0]).toBe(next)
      } finally {
        dispose()
      }
    },
  )

  test('a rejected native snapshot refreshes the choices without retrying the write', async () => {
    const observed = conflict('retained', 'old')
    const { view, resolve, list, publish, success, dispose } = mount(observed)
    try {
      list.mockResolvedValueOnce([conflict('retained', 'unseen')])
      resolve.mockRejectedValueOnce(new Error('stale projection'))
      await fireEvent.click(view.getByRole('button', { name: 'Keep retained' }))
      await view.findByRole('button', { name: 'Keep unseen' })
      expect(resolve).toHaveBeenCalledOnce()
      expect(publish).not.toHaveBeenCalled()
      expect(success).not.toHaveBeenCalled()
    } finally {
      dispose()
    }
  })
})
