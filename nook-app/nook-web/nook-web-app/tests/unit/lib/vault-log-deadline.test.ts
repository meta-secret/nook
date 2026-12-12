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
  const pausedAt = Date.now()
  Effect.runSync(Deferred.succeed(pending, void 0))
  await cleanup
  expect(Date.now()).toBe(pausedAt)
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

test('suspension waits for a held count and rejects queued viewer work before storage cleanup', async () => {
  browserLogRuntime.initWasmLogging()
  const pending = Deferred.makeUnsafe<number>()
  const count = vi.spyOn(wasm, 'log_count').mockResolvedValue(5)
  count.mockImplementationOnce(() => Effect.runPromise(Deferred.await(pending)))
  const clear = vi.spyOn(wasm, 'log_clear').mockResolvedValue()
  const dump = vi.spyOn(wasm, 'log_dump_page')
  const query: Parameters<typeof browserLogRuntime.dumpLogs>[0] = {
    minLevel: LogLevel.Info,
    limit: 10,
    offset: 0,
  }
  const reading = browserLogRuntime.logCount()
  await vi.advanceTimersByTimeAsync(10)
  const queuedCount = browserLogRuntime.logCount()
  const queuedDump = browserLogRuntime.dumpLogs(query)
  const queuedClear = browserLogRuntime.clearLogs()
  const queuedFlush = browserLogRuntime.flushLogs()
  const suspended = vi.fn()
  const cleanup = browserLogRuntime.suspendWasmLogging().then(suspended)
  try {
    await vi.advanceTimersByTimeAsync(10)
    expect(suspended).not.toHaveBeenCalled()
    expect(count).toHaveBeenCalledOnce()
    expect(clear).not.toHaveBeenCalled()
    expect(dump).not.toHaveBeenCalled()
  } finally {
    Effect.runSync(Deferred.succeed(pending, 3))
  }
  expect(await reading).toBe(3)
  expect(await queuedCount).toBe(0)
  expect(await queuedDump).toHaveLength(0)
  await queuedClear
  await queuedFlush
  await cleanup
  expect(suspended).toHaveBeenCalledOnce()
  expect(wasm.log_flush).not.toHaveBeenCalled()
  expect(count).toHaveBeenCalledOnce()
  expect(clear).not.toHaveBeenCalled()
  expect(dump).not.toHaveBeenCalled()
})

test('parallel count and dump finish in order before clear, which holds the writer through suspension', async () => {
  vi.useRealTimers()
  browserLogRuntime.initWasmLogging()
  const count = vi.spyOn(wasm, 'log_count')
  const dump = vi.spyOn(wasm, 'log_dump_page')
  const pending = Deferred.makeUnsafe<void>()
  const clear = vi
    .spyOn(wasm, 'log_clear')
    .mockImplementationOnce(() => Effect.runPromise(Deferred.await(pending)))
  const query: Parameters<typeof browserLogRuntime.dumpLogs>[0] = {
    minLevel: LogLevel.Info,
    limit: 10,
    offset: 0,
  }
  const countResult = browserLogRuntime.logCount()
  const pageResult = browserLogRuntime.dumpLogs(query)
  const clearing = browserLogRuntime.clearLogs()
  try {
    expect(await countResult).toBe(0)
    expect(await pageResult).toHaveLength(0)
    await vi.waitFor(() => expect(clear).toHaveBeenCalledOnce())
    expect(count).toHaveBeenCalledBefore(dump)
    expect(dump).toHaveBeenCalledBefore(clear)
    const suspended = vi.fn()
    const cleanup = browserLogRuntime.suspendWasmLogging().then(suspended)
    await browserLogRuntime.clearLogs()
    expect(suspended).not.toHaveBeenCalled()
    Effect.runSync(Deferred.succeed(pending, void 0))
    await clearing
    await cleanup
    expect(suspended).toHaveBeenCalledOnce()
    expect(clear).toHaveBeenCalledOnce()
  } finally {
    Effect.runSync(Deferred.succeed(pending, void 0))
  }
})

test('clear waits for a held viewer page to be released and the next count can proceed', async () => {
  vi.useRealTimers()
  browserLogRuntime.initWasmLogging()
  const page = await wasm.log_dump_page(LogLevel.Info, 10, 0)
  const release = vi.spyOn(page, 'free')
  const pending = Deferred.makeUnsafe<wasm.NookLogEntries>()
  const dump = vi
    .spyOn(wasm, 'log_dump_page')
    .mockImplementationOnce(() => Effect.runPromise(Deferred.await(pending)))
  const clear = vi.spyOn(wasm, 'log_clear')
  const query: Parameters<typeof browserLogRuntime.dumpLogs>[0] = {
    minLevel: LogLevel.Info,
    limit: 10,
    offset: 0,
  }
  const reading = browserLogRuntime.dumpLogs(query)
  const clearing = browserLogRuntime.clearLogs()
  try {
    await vi.waitFor(() => expect(dump).toHaveBeenCalledOnce())
    expect(clear).not.toHaveBeenCalled()
  } finally {
    Effect.runSync(Deferred.succeed(pending, page))
  }
  await reading
  await clearing
  expect(release).toHaveBeenCalledOnce()
  expect(release).toHaveBeenCalledBefore(clear)
  expect(await browserLogRuntime.logCount()).toBe(0)
})

test('a failed viewer operation preserves its error and releases the writer', async () => {
  browserLogRuntime.initWasmLogging()
  const failure = new Error('viewer unavailable')
  vi.spyOn(wasm, 'log_count').mockRejectedValueOnce(failure)
  await expect(browserLogRuntime.logCount()).rejects.toBe(failure)
  await browserLogRuntime.flushLogs()
  expect(wasm.log_flush).toHaveBeenCalledOnce()
})

test('the persisted snapshot completes with page timers paused after the explicit flush', async () => {
  browserLogRuntime.initWasmLogging()
  const query: Parameters<typeof browserLogRuntime.dumpLogs>[0] = {
    minLevel: LogLevel.Trace,
    limit: 10,
    offset: 0,
  }
  // Prepare a real generated page before the pause. The IndexedDB test
  // double uses its own timers, unlike the browser's storage transaction.
  vi.useRealTimers()
  const page = await wasm.log_dump_page(
    query.minLevel,
    query.limit,
    query.offset,
  )
  vi.spyOn(wasm, 'log_count').mockResolvedValueOnce(0)
  vi.spyOn(wasm, 'log_dump_page').mockResolvedValueOnce(page)
  const release = vi.spyOn(page, 'free')
  vi.useFakeTimers()
  const before = Date.now()
  await browserLogRuntime.flushLogs()
  const snapshot = [
    browserLogRuntime.logCount(),
    browserLogRuntime.dumpLogs(query),
  ] as const
  const [total, entries] = await Promise.all(snapshot)
  expect(total).toBe(0)
  expect(entries).toHaveLength(0)
  expect(release).toHaveBeenCalledOnce()
  expect(Date.now()).toBe(before)
  expect(vi.getTimerCount()).toBe(0)
})
