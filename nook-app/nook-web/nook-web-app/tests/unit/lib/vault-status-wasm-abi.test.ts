import { Effect } from 'effect'
import { expect, test, vi } from 'vitest'
import * as wasm from '$app-wasm'
import { VaultManagerRuntime } from '$lib/nook'
import { NookFailureFixture } from '../nook-failure-fixture'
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
      switch (attempt._tag) {
        case 'Success':
          throw new Error('A locked vault cannot delete secrets')
        case 'Failure':
          expect(attempt.failure.cause).toBeInstanceOf(Error)
          expect(attempt.failure.cause).toHaveProperty('name', 'NookFailure')
          break
      }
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

test('a rejected status read logs only its typed category and permanently releases the receiver', async () => {
  const failure: wasm.NookFailure = {
    kind: 'engine',
    detail: { kind: 'output' },
  }
  const rejection = new NookFailureFixture(failure)
  const receive = vi
    .spyOn(wasm.NookVaultStatusReceiver.prototype, 'next_status_batch')
    .mockRejectedValueOnce(rejection)
  const release = vi.spyOn(wasm.NookVaultStatusReceiver.prototype, 'free')
  const warning = vi.spyOn(wasm, 'log_record_with_data')
  const plain = vi.spyOn(wasm, 'log_record')
  const manager = (await new VaultManagerRuntime().open())._unsafeUnwrap()
  try {
    await vi.waitFor(() => expect(release).toHaveBeenCalledOnce())
    expect(receive).toHaveBeenCalledOnce()
    expect(warning).toHaveBeenCalledWith(
      LogLevel.Warn,
      'wasm',
      'status channel failed',
      '{"kind":"engine"}',
    )
    expect(JSON.stringify(warning.mock.calls)).not.toContain(rejection.message)
    expect(JSON.stringify(plain.mock.calls)).not.toContain(rejection.message)
  } finally {
    manager.free()
    await browserLogRuntime.suspendWasmLogging()
    vi.restoreAllMocks()
  }
})
