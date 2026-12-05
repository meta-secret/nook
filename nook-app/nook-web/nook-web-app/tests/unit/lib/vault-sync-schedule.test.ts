import { afterEach, describe, expect, test, vi } from 'vitest'
import {
  ActiveVaultSyncSchedule,
  VaultSyncTick,
  VaultSyncTrigger,
} from '$lib/vault/sync-schedule'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})

describe('active vault sync schedule', () => {
  test('only fresh idle confirmations extend the deadline, with a base interval after a failure or local write', async () => {
    vi.useFakeTimers()
    const callback = vi.fn()
    const nextIdleInterval = vi.fn((current: number) =>
      Math.min(4000, current * 2),
    )
    const schedule = new ActiveVaultSyncSchedule({
      callback,
      intervalMs: 1000,
      nextIdleInterval,
    })
    try {
      await vi.advanceTimersByTimeAsync(1000)
      schedule.idleConfirmation()()
      await vi.advanceTimersByTimeAsync(1999)
      expect(callback).toHaveBeenCalledOnce()
      await vi.advanceTimersByTimeAsync(1)
      schedule.idleConfirmation()()
      await vi.advanceTimersByTimeAsync(3999)
      expect(callback).toHaveBeenCalledTimes(2)
      await vi.advanceTimersByTimeAsync(1)
      // No confirmation on a failed check.
      await vi.advanceTimersByTimeAsync(1000)
      expect(callback).toHaveBeenCalledTimes(4)
      const late = schedule.idleConfirmation()
      schedule.localChange()
      late()
      await vi.advanceTimersByTimeAsync(1000)
      expect(callback).toHaveBeenCalledTimes(5)
      const stale = schedule.idleConfirmation()
      schedule.stop()
      stale()
      await vi.advanceTimersByTimeAsync(4000)
      expect(callback).toHaveBeenCalledTimes(5)
      expect(nextIdleInterval.mock.calls).toEqual([[1000], [2000]])
    } finally {
      schedule.stop()
    }
  })

  test('keeps one pending wake through a busy periodic tick', async () => {
    vi.useFakeTimers()
    const callback = vi
      .fn()
      .mockReturnValueOnce(VaultSyncTick.Busy)
      .mockReturnValueOnce(VaultSyncTick.Busy)
    const schedule = new ActiveVaultSyncSchedule({ callback, intervalMs: 1000 })
    try {
      await vi.advanceTimersByTimeAsync(700)
      window.dispatchEvent(new Event('focus'))
      await vi.advanceTimersByTimeAsync(300)
      window.dispatchEvent(new Event('focus'))
      await vi.advanceTimersByTimeAsync(400)
      expect(callback.mock.calls).toEqual([
        [VaultSyncTrigger.Resume],
        [VaultSyncTrigger.Periodic],
        [VaultSyncTrigger.Resume],
      ])
    } finally {
      schedule.stop()
    }
  })

  test('pauses network ticks while hidden or offline and coalesces the catch-up', async () => {
    vi.useFakeTimers()
    const online = vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
    const visible = vi
      .spyOn(document, 'visibilityState', 'get')
      .mockReturnValue('hidden')
    const callback = vi.fn()
    const schedule = new ActiveVaultSyncSchedule({ callback, intervalMs: 1000 })
    try {
      await vi.advanceTimersByTimeAsync(8000)
      visible.mockReturnValue('visible')
      document.dispatchEvent(new Event('visibilitychange'))
      await vi.advanceTimersByTimeAsync(2000)
      expect(callback).not.toHaveBeenCalled()
      online.mockReturnValue(true)
      window.dispatchEvent(new Event('online'))
      window.dispatchEvent(new Event('focus'))
      await vi.advanceTimersByTimeAsync(200)
      expect(callback).toHaveBeenCalledExactlyOnceWith(VaultSyncTrigger.Resume)
      visible.mockReturnValue('hidden')
      document.dispatchEvent(new Event('visibilitychange'))
      await vi.advanceTimersByTimeAsync(3000)
      expect(callback).toHaveBeenCalledOnce()
      visible.mockReturnValue('visible')
      document.dispatchEvent(new Event('visibilitychange'))
      await vi.advanceTimersByTimeAsync(1000)
      expect(callback).toHaveBeenCalledTimes(3)
    } finally {
      schedule.stop()
    }
  })

  test('coalesces only the fixed peer hint and never republishes a wake', async () => {
    vi.useFakeTimers()
    const channel = { onmessage: vi.fn(), postMessage: vi.fn(), close: vi.fn() }
    const Channel = vi.fn(function () {
      return channel
    })
    vi.stubGlobal('BroadcastChannel', Channel)
    const callback = vi.fn()
    const schedule = new ActiveVaultSyncSchedule({
      callback,
      intervalMs: 1000,
      storeId: 'store-a',
    })
    try {
      expect(Channel).toHaveBeenCalledExactlyOnceWith('nook-vault-sync:store-a')
      channel.onmessage({ data: { changed: true } })
      await vi.advanceTimersByTimeAsync(250)
      expect(callback).not.toHaveBeenCalled()
      channel.onmessage({ data: 'changed' })
      channel.onmessage({ data: 'changed' })
      await vi.advanceTimersByTimeAsync(200)
      expect(callback).toHaveBeenCalledExactlyOnceWith(VaultSyncTrigger.Resume)
      expect(channel.postMessage).not.toHaveBeenCalled()
      schedule.stop()
      channel.onmessage({ data: 'changed' })
      await vi.advanceTimersByTimeAsync(2000)
      expect(callback).toHaveBeenCalledOnce()
      expect(channel.close).toHaveBeenCalledOnce()
    } finally {
      schedule.stop()
    }
  })
  test('coalesces resume signals, preserves periodic checks and cancels pending work on stop', async () => {
    vi.useFakeTimers()
    const callback = vi.fn()
    const request: ConstructorParameters<typeof ActiveVaultSyncSchedule>[0] = {
      callback,
      intervalMs: 1000,
    }
    const schedule = new ActiveVaultSyncSchedule(request)
    try {
      window.dispatchEvent(new Event('focus'))
      window.dispatchEvent(new Event('online'))
      document.dispatchEvent(new Event('visibilitychange'))
      await vi.advanceTimersByTimeAsync(500)
      expect(callback).toHaveBeenCalledExactlyOnceWith(VaultSyncTrigger.Resume)
      await vi.advanceTimersByTimeAsync(500)
      expect(callback).toHaveBeenCalledTimes(2)
      expect(callback).toHaveBeenLastCalledWith(VaultSyncTrigger.Periodic)
      window.dispatchEvent(new Event('focus'))
      schedule.stop()
      window.dispatchEvent(new Event('online'))
      await vi.advanceTimersByTimeAsync(2000)
      expect(callback).toHaveBeenCalledTimes(2)
    } finally {
      schedule.stop()
    }
  })

  test('invokes its callback on every scheduled tick', async () => {
    vi.useFakeTimers()
    const callback = vi.fn()
    const schedule = new ActiveVaultSyncSchedule({
      callback,
      intervalMs: 1_000,
    })

    await vi.advanceTimersByTimeAsync(3_000)

    expect(callback).toHaveBeenCalledTimes(3)
    schedule.stop()
  })

  test('stopping the prior schedule prevents its later ticks', async () => {
    vi.useFakeTimers()
    const priorCallback = vi.fn()
    const nextCallback = vi.fn()
    const prior = new ActiveVaultSyncSchedule({
      callback: priorCallback,
      intervalMs: 1_000,
    })

    prior.stop()
    const next = new ActiveVaultSyncSchedule({
      callback: nextCallback,
      intervalMs: 1_000,
    })
    await vi.advanceTimersByTimeAsync(2_000)

    expect(priorCallback).not.toHaveBeenCalled()
    expect(nextCallback).toHaveBeenCalledTimes(2)
    next.stop()
  })

  test('stop prevents subsequent callbacks', async () => {
    vi.useFakeTimers()
    const callback = vi.fn()
    const schedule = new ActiveVaultSyncSchedule({
      callback,
      intervalMs: 1_000,
    })

    await vi.advanceTimersByTimeAsync(1_000)
    schedule.stop()
    await vi.advanceTimersByTimeAsync(5_000)

    expect(callback).toHaveBeenCalledOnce()
  })
})
