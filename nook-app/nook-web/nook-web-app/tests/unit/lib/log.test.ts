import { describe, expect, it, vi } from 'vitest'
import { browserLogRuntime } from '$lib/runtime/log'

describe('isIgnoredErrorSource', () => {
  it('ignores browser extension origins', () => {
    expect(
      browserLogRuntime.isIgnoredErrorSource(
        'chrome-extension://abc/bootstrap-autofill-overlay.js',
      ),
    ).toBe(true)
    expect(
      browserLogRuntime.isIgnoredErrorSource('moz-extension://abc/script.js'),
    ).toBe(true)
  })

  it('ignores autofill overlay filenames', () => {
    expect(
      browserLogRuntime.isIgnoredErrorSource(
        'https://app.example/bootstrap-autofill-overlay.js:16:17235',
      ),
    ).toBe(true)
  })

  it('keeps app script sources', () => {
    expect(
      browserLogRuntime.isIgnoredErrorSource(
        'https://app.example/assets/index.js',
      ),
    ).toBe(false)
  })
})

it('persists only method, status and categories from untrusted browser interceptors', async () => {
  const canary = 'private-canary'
  const original = vi.fn()
  const consoleStub = { ...console, error: original, warn: vi.fn() }
  const handlers = new EventTarget()
  const error = new Error(canary)
  error.name = canary
  error.stack = canary
  const object = { token: canary, toJSON: vi.fn(() => canary) }
  const denied: ResponseInit = { status: 401, statusText: canary }
  const response = new Response(canary, denied)
  const fetchStub = vi.fn(async () => response)
  vi.resetModules()
  const wasm = await import('$app-wasm')
  await wasm.default()
  const record = vi.spyOn(wasm, 'log_record').mockImplementation(() => {})
  vi.spyOn(window, 'addEventListener').mockImplementation(
    handlers.addEventListener.bind(handlers),
  )
  vi.stubGlobal('console', consoleStub)
  vi.stubGlobal('fetch', fetchStub)
  const { browserLogRuntime: runtime } = await import('$lib/runtime/log')
  try {
    const url =
      'https://' +
      canary +
      ':' +
      canary +
      '@example.test/' +
      canary +
      '?key=' +
      canary +
      '#' +
      canary
    const custom: RequestInit = { method: canary }
    await fetch(url, custom)
    const event: ErrorEventInit = { error, filename: url, message: canary }
    handlers.dispatchEvent(new ErrorEvent('error', event))
    const rejection = new Event('unhandledrejection')
    const reason: PropertyDescriptor = { value: object }
    Object.defineProperty(rejection, 'reason', reason)
    handlers.dispatchEvent(rejection)

    runtime.initWasmLogging()
    console.error(canary, error, object)
    expect(original).toHaveBeenCalledWith(canary, error, object)
    const post: RequestInit = { method: 'POST' }
    await fetch(new Request('https://example.test/' + canary, post))
    expect(record).toHaveBeenCalledWith(
      'warn',
      'fetch',
      'HTTP 401 method=OTHER',
    )
    expect(record).toHaveBeenCalledWith('warn', 'fetch', 'HTTP 401 method=POST')
    expect(record).toHaveBeenCalledWith('error', 'window', 'error')
    expect(record).toHaveBeenCalledWith(
      'error',
      'unhandledrejection',
      'nonError',
    )
    expect(record).toHaveBeenCalledWith(
      'error',
      'console',
      'method=error arguments=3',
    )
    expect(object.toJSON).not.toHaveBeenCalled()
    expect(JSON.stringify(record.mock.calls)).not.toContain(canary)
    expect(JSON.stringify(record.mock.calls)).not.toContain('example.test')
  } finally {
    await runtime.suspendWasmLogging()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  }
})
