import { beforeAll, describe, expect, onTestFinished, test, vi } from 'vitest'
import initNookWasm, {
  NookClientRunModeUtil,
  NookRuntimeConfig,
} from '$app-wasm'
import {
  ActiveVaultIdleSession,
  type VaultIdleSessionTrackerConfiguration,
  VaultIdleSessionTracker,
  VaultIdleSessionStartKind,
  VaultIdleWarningKind,
} from '$lib/vault/idle-session-tracker'

beforeAll(async () => {
  await initNookWasm()
})

describe('resolveVaultIdleTimeoutMs', () => {
  test('production build uses five minute default', () => {
    const config = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('production'),
      false,
    )
    expect(config.resolve_default_vault_idle_timeout_ms()).toBe(5 * 60_000)
    expect(config.resolve_vault_idle_timeout_ms('1000')).toBe(5 * 60_000)
  })

  test('e2e build honors VITE_VAULT_IDLE_TIMEOUT_MS', () => {
    const config = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('production'),
      true,
    )
    expect(config.resolve_vault_idle_timeout_ms('2500')).toBe(2500)
  })

  test('rejects values below minimum in dev/e2e', () => {
    const config = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('development'),
      false,
    )
    expect(config.resolve_vault_idle_timeout_ms('100')).toBe(5 * 60_000)
  })
})

describe('resolveVaultIdleWarningMs', () => {
  test('production build uses thirty second warning', () => {
    const config = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('prod'),
      false,
    )
    expect(config.resolve_default_vault_idle_warning_ms()).toBe(30_000)
  })

  test('e2e can disable warning', () => {
    const config = new NookRuntimeConfig(
      NookClientRunModeUtil.parse('prod'),
      true,
    )
    expect(config.resolve_vault_idle_warning_ms('0')).toBe(0)
  })
})

describe('createVaultIdleSessionTracker', () => {
  test('fires expire callback after timeout with no activity', async () => {
    let expired = false
    const tracker = new VaultIdleSessionTracker({
      timeoutMs: 50,
      warning: { kind: VaultIdleWarningKind.Disabled },
      onExpire: () => {
        expired = true
      },
    })

    const started = tracker.start()
    if (started.kind !== VaultIdleSessionStartKind.Tracking)
      throw new Error('DOM is required')
    const active = started.session
    await new Promise((resolve) => setTimeout(resolve, 120))
    active.stop()
    expect(expired).toBe(true)
  })

  test('activity resets the idle timer', async () => {
    let expired = false
    const tracker = new VaultIdleSessionTracker({
      timeoutMs: 80,
      warning: { kind: VaultIdleWarningKind.Disabled },
      onExpire: () => {
        expired = true
      },
    })

    const started = tracker.start()
    if (started.kind !== VaultIdleSessionStartKind.Tracking)
      throw new Error('DOM is required')
    const active = started.session
    await new Promise((resolve) => setTimeout(resolve, 40))
    active.recordActivity()
    await new Promise((resolve) => setTimeout(resolve, 60))
    expect(expired).toBe(false)
    active.stop()
  })

  test('expiration detaches every activity listener before locking', async () => {
    const removeListener = vi.spyOn(document, 'removeEventListener')
    const tracker = new VaultIdleSessionTracker({
      timeoutMs: 30,
      warning: { kind: VaultIdleWarningKind.Disabled },
      onExpire: () => {
        // Expiration already detached the active capability.
      },
    })

    const started = tracker.start()
    if (started.kind !== VaultIdleSessionStartKind.Tracking)
      throw new Error('DOM is required')
    const active = started.session
    try {
      await new Promise((resolve) => setTimeout(resolve, 80))
      for (const event of [
        'pointerdown',
        'keydown',
        'touchstart',
        'scroll',
        'click',
      ]) {
        expect(removeListener).toHaveBeenCalledWith(event, expect.any(Function))
      }
    } finally {
      active.stop()
      removeListener.mockRestore()
    }
  })
})

class IdleScenario {
  readonly warn = vi.fn<() => void>()
  readonly expire = vi.fn<() => void>()
  readonly active: ActiveVaultIdleSession

  constructor(leadMs: number) {
    vi.useFakeTimers()
    const configuration: VaultIdleSessionTrackerConfiguration = {
      timeoutMs: 1000,
      warning: {
        kind: VaultIdleWarningKind.Enabled,
        leadMs,
        notify: this.warn,
      },
      onExpire: this.expire,
    }
    const session: ConstructorParameters<typeof ActiveVaultIdleSession>[0] = {
      configuration,
      activityDocument: document,
    }
    this.active = new ActiveVaultIdleSession(session)
    onTestFinished(() => {
      this.active.stop()
      vi.restoreAllMocks()
      vi.useRealTimers()
    })
  }
}

test('a scroll burst shares one wake-up and uses the last activity for both deadlines', () => {
  const scenario = new IdleScenario(250)
  expect(vi.getTimerCount()).toBe(1)
  const schedule = vi.spyOn(globalThis, 'setTimeout')
  for (let index = 0; index < 50; index++) {
    vi.advanceTimersByTime(10)
    document.dispatchEvent(new Event('scroll'))
  }
  expect(schedule).not.toHaveBeenCalled()
  vi.advanceTimersByTime(749)
  expect(scenario.warn).not.toHaveBeenCalled()
  vi.advanceTimersByTime(1)
  expect(scenario.warn).toHaveBeenCalledOnce()
  vi.advanceTimersByTime(249)
  expect(scenario.expire).not.toHaveBeenCalled()
  vi.advanceTimersByTime(1)
  expect(scenario.expire).toHaveBeenCalledOnce()
  expect(vi.getTimerCount()).toBe(0)
})

test('expiry survives a throwing warning and detaches before late input', () => {
  const scenario = new IdleScenario(250)
  scenario.warn.mockImplementationOnce(() => {
    throw new Error('warning failed')
  })
  expect(() => vi.advanceTimersByTime(750)).toThrow('warning failed')
  vi.advanceTimersByTime(250)
  expect(scenario.expire).toHaveBeenCalledOnce()
  document.dispatchEvent(new Event('click'))
  expect(vi.getTimerCount()).toBe(0)
})

test('a warning can renew, then stop the session without reviving an obsolete timer', () => {
  const scenario = new IdleScenario(750)
  scenario.warn.mockImplementationOnce(() => scenario.active.recordActivity())
  scenario.warn.mockImplementationOnce(() => scenario.active.stop())
  vi.advanceTimersByTime(500)
  expect(scenario.warn).toHaveBeenCalledTimes(2)
  expect(vi.getTimerCount()).toBe(0)
  vi.advanceTimersByTime(1000)
  expect(scenario.expire).not.toHaveBeenCalled()
})

test('a hidden session still expires despite a backward wall-clock adjustment', () => {
  const scenario = new IdleScenario(250)
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
  document.dispatchEvent(new Event('visibilitychange'))
  vi.setSystemTime(Date.now() - 5000)
  vi.advanceTimersByTime(1000)
  expect(scenario.warn).toHaveBeenCalledOnce()
  expect(scenario.expire).toHaveBeenCalledOnce()
})

test.each(['click', 'visibilitychange'])(
  'overdue %s locks immediately after sleep without a stale warning',
  (event) => {
    const scenario = new IdleScenario(250)
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible')
    vi.setSystemTime(Date.now() + 10_000)
    document.dispatchEvent(new Event(event))
    expect(scenario.expire).toHaveBeenCalledOnce()
    expect(scenario.warn).not.toHaveBeenCalled()
    expect(vi.getTimerCount()).toBe(0)
  },
)

test.each([-1, 0, 1000, 1001])(
  'invalid %i ms warning leaves only expiry',
  (leadMs) => {
    const scenario = new IdleScenario(leadMs)
    vi.advanceTimersByTime(1000)
    expect(scenario.warn).not.toHaveBeenCalled()
    expect(scenario.expire).toHaveBeenCalledOnce()
  },
)

test('a long test-mode timeout is broken into browser-safe wake-ups without changing expiry', () => {
  vi.useFakeTimers()
  const expire = vi.fn()
  const configuration: VaultIdleSessionTrackerConfiguration = {
    timeoutMs: 2_147_483_648,
    warning: { kind: VaultIdleWarningKind.Disabled },
    onExpire: expire,
  }
  const session: ConstructorParameters<typeof ActiveVaultIdleSession>[0] = {
    configuration,
    activityDocument: document,
  }
  const active = new ActiveVaultIdleSession(session)
  try {
    vi.advanceTimersByTime(2_147_483_647)
    expect(expire).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(expire).toHaveBeenCalledOnce()
  } finally {
    active.stop()
    vi.useRealTimers()
  }
})
