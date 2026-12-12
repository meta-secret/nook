import { Effect } from 'effect'
import { expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import { VaultManagerRuntime } from '$lib/nook'
import { browserLogRuntime, LogLevel } from '$lib/runtime/log'

test('a detached read allows mutable manager calls and closes on manager release', () =>
  Effect.runPromise(
    Effect.gen(function* () {
      const manager = new wasm.NookVaultManager()
      const receiver = manager.status_receiver()
      const delivery = receiver.next_status_batch()
      // Even a rejected operation on a locked vault emits its start status.
      const attempt = yield* Effect.result(
        Effect.tryPromise(() => manager.delete_secret('missing')),
      )
      const batch = yield* Effect.promise(() => delivery)
      const closing = receiver.next_status_batch()
      manager.free()
      const closed = yield* Effect.promise(() => closing).pipe(
        Effect.ensuring(Effect.sync(() => receiver.free())),
      )
      expect(attempt._tag).toBe('Failure')
      const expected: wasm.NookVaultStatusBatch = {
        kind: 'Messages',
        messages: ['DELETE_SECRET_START'],
      }
      expect(batch).toEqual(expected)
      expect(closed.kind).toBe('Closed')
    }),
  ))

test('the runtime drains debug statuses without polling and releases its receiver once', async () => {
  const release = vi.spyOn(wasm.NookVaultStatusReceiver.prototype, 'free')
  const poll = vi.spyOn(wasm.NookVaultManager.prototype, 'drain_status_log')
  const record = vi.spyOn(wasm, 'log_record')
  const initialLevel = browserLogRuntime.getLogLevel()
  const opened = await new VaultManagerRuntime().open()
  const manager = opened._unsafeUnwrap()
  try {
    browserLogRuntime.setLogLevel(LogLevel.Debug)
    await expect(manager.delete_secret('missing')).rejects.toThrow()
  } finally {
    manager.free()
  }
  try {
    await vi.waitFor(() => expect(release).toHaveBeenCalledOnce())
    expect(record).toHaveBeenCalledWith(
      LogLevel.Debug,
      'wasm',
      'DELETE_SECRET_START',
    )
    expect(poll).not.toHaveBeenCalled()
  } finally {
    browserLogRuntime.setLogLevel(initialLevel)
    await browserLogRuntime.suspendWasmLogging()
    vi.restoreAllMocks()
  }
})
