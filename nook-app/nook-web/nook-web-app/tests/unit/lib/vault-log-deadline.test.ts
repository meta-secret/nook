import { Deferred, Effect } from 'effect'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import {
  browserLogRuntime,
  LogLevel,
  type SerializedLogContext,
} from '$lib/runtime/log'

beforeEach(() => {
  vi.useFakeTimers()
  vi.spyOn(wasm, 'log_flush').mockResolvedValue()
  vi.spyOn(wasm, 'log_record').mockImplementation(() => {})
  vi.spyOn(wasm, 'log_record_with_data').mockImplementation(() => {})
})

afterEach(async () => {
  await browserLogRuntime.suspendWasmLogging()
  vi.restoreAllMocks()
  vi.useRealTimers()
})

test('idle and filtered logs do no work, then messages share the first write deadline', async () => {
  browserLogRuntime.initWasmLogging()
  const log = browserLogRuntime.createLogger('deadline')
  log.debug('filtered')
  await vi.advanceTimersByTimeAsync(2000)
  expect(wasm.log_flush).not.toHaveBeenCalled()
  log.info('first')
  await vi.advanceTimersByTimeAsync(200)
  const context: SerializedLogContext = {
    message: 'second',
    serializedContext: '{}',
  }
  log.infoWithContext(context)
  await vi.advanceTimersByTimeAsync(49)
  expect(wasm.log_flush).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(1)
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  await vi.advanceTimersByTimeAsync(2000)
  expect(wasm.log_flush).toHaveBeenCalledOnce()
})

test('startup replay, structured records and Rust-only echoes each activate a write', async () => {
  const log = browserLogRuntime.createLogger('deadline')
  log.info('before initialization')
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).not.toHaveBeenCalled()
  browserLogRuntime.initWasmLogging()
  expect(wasm.log_record).toHaveBeenCalledWith(
    LogLevel.Info,
    'deadline',
    'before initialization',
  )
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  const context: SerializedLogContext = {
    message: 'structured',
    serializedContext: '{}',
  }
  log.infoWithContext(context)
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).toHaveBeenCalledTimes(2)
  window.__nookConsole?.echo(LogLevel.Info, 'native tracing')
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).toHaveBeenCalledTimes(3)
  expect(wasm.log_record).toHaveBeenCalledOnce()
})

test('an explicit flush cancels its timer and a failed automatic write does not stall later work', async () => {
  browserLogRuntime.initWasmLogging()
  const log = browserLogRuntime.createLogger('deadline')
  log.info('explicit')
  await browserLogRuntime.flushLogs()
  await vi.advanceTimersByTimeAsync(1000)
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  vi.mocked(wasm.log_flush).mockRejectedValueOnce(
    new Error('storage unavailable'),
  )
  log.info('rejected')
  await vi.advanceTimersByTimeAsync(250)
  log.info('later')
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).toHaveBeenCalledTimes(3)
})

test('a slow write admits one trailing batch and suspension waits before reset', async () => {
  browserLogRuntime.initWasmLogging()
  const pending = Deferred.makeUnsafe<void>()
  vi.mocked(wasm.log_flush).mockImplementationOnce(() =>
    Effect.runPromise(Deferred.await(pending)),
  )
  const log = browserLogRuntime.createLogger('deadline')
  log.info('active')
  await vi.advanceTimersByTimeAsync(250)
  log.info('after start')
  await vi.advanceTimersByTimeAsync(1000)
  log.info('coalesced')
  await vi.advanceTimersByTimeAsync(1000)
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  const suspended = vi.fn()
  const cleanup = browserLogRuntime.suspendWasmLogging().then(suspended)
  await vi.advanceTimersByTimeAsync(1000)
  expect(suspended).not.toHaveBeenCalled()
  Effect.runSync(Deferred.succeed(pending, void 0))
  await vi.advanceTimersByTimeAsync(10)
  await cleanup
  expect(suspended).toHaveBeenCalledOnce()
  expect(wasm.log_flush).toHaveBeenCalledTimes(2)
  await vi.advanceTimersByTimeAsync(1000)
  expect(wasm.log_flush).toHaveBeenCalledTimes(2)
})

test('suspension persists queued work and reinitialization resumes from the backlog', async () => {
  browserLogRuntime.initWasmLogging()
  const log = browserLogRuntime.createLogger('deadline')
  log.info('queued')
  await browserLogRuntime.suspendWasmLogging()
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  log.info('while suspended')
  await vi.advanceTimersByTimeAsync(1000)
  expect(wasm.log_record).toHaveBeenCalledOnce()
  expect(wasm.log_flush).toHaveBeenCalledOnce()
  browserLogRuntime.initWasmLogging()
  await browserLogRuntime.waitForWasmLogging()
  expect(wasm.log_record).toHaveBeenCalledWith(
    LogLevel.Info,
    'deadline',
    'while suspended',
  )
  await vi.advanceTimersByTimeAsync(250)
  expect(wasm.log_flush).toHaveBeenCalledTimes(2)
})
