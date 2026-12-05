import { afterEach, describe, expect, test, vi } from 'vitest'
import {
  ActiveVaultSyncSchedule,
  VaultSyncTrigger,
} from '$lib/vault/sync-schedule'

afterEach(() => {
  vi.useRealTimers()
})

describe('active vault sync schedule', () => {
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
