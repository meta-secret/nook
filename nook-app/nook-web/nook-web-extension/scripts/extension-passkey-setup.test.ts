import {
  IDBDatabase,
  IDBFactory,
  IDBKeyRange,
  IDBOpenDBRequest,
  IDBRequest,
  IDBTransaction,
} from 'fake-indexeddb'
import './session-message-dispatch-test-support'
import { ExtensionDevicePassphrase } from '../src/offscreen/extension-device-passphrase'
import { beforeAll, expect, spyOn, test } from 'bun:test'
import {
  configure_vault_application,
  NookDevicePassphraseEntry,
  NookDevicePassphraseSetup,
  DeviceMode,
  NookVaultManager,
  VaultApplication,
} from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import {
  handleSessionMessage,
  type HandleSessionMessageArgs,
  type SessionOperationContext,
} from '../src/offscreen/session-operations'
import { ExtensionSessionMessageType } from '../src/lib/extension-session-message-type'
import {
  MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
  type ExtensionSessionRequest,
} from '../src/offscreen/session-request-adapter'
import { SessionOperationFailureKind } from '../src/lib/session-operation-queue'

beforeAll(() => {
  configure_vault_application(VaultApplication.Extension)
})

class ExtensionPasskeySetupFixture {
  readonly manager = new NookVaultManager()
  readonly events: string[] = []

  context(): SessionOperationContext {
    return {
      ensureWasm: async () => {
        throw new Error('Setup must use the retained manager')
      },
      getManager: async () => this.manager,
      activateSession: async () => {
        this.events.push('activated')
        return {
          deviceId: 'app_extension',
          devicePublicKey: 'public',
          deviceSigningPublicKey: 'signer',
        }
      },
      deviceResult: async () => {
        throw new Error('Setup must activate the session')
      },
      resetOperations: () => {
        throw new Error('Setup must not reset unrelated state')
      },
    }
  }

  request(): ExtensionSessionRequest {
    return {
      type: ExtensionSessionMessageType.FinishPasskeySetup,
      payload: {
        passkeyLabel: 'Extension passkey',
        credentialId: [1],
        userHandle: [2],
        prfInput: [3],
        prfOutput: [4],
        deviceMode: DeviceMode.Standard,
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    }
  }

  async run() {
    const request: HandleSessionMessageArgs = {
      message: this.request(),
      context: this.context(),
    }
    return handleSessionMessage(request)
  }
}

test('protects even a legacy Standard request with high security before activation', async () => {
  const fixture = new ExtensionPasskeySetupFixture()
  const finish = spyOn(
    fixture.manager,
    'finish_device_protection_with_mode',
  ).mockImplementation(async () => {
    fixture.events.push('protected')
  })
  const record = spyOn(
    fixture.manager,
    'record_extension_passkey_creation',
  ).mockImplementation(async (label) => {
    fixture.events.push(label)
  })
  try {
    const outcome = await fixture.run()
    expect(outcome.isOk()).toBe(true)
    expect(fixture.events).toEqual([
      'protected',
      'Extension passkey',
      'activated',
    ])
    expect(finish.mock.calls[0]?.[4]).toBe(DeviceMode.AntiHacker)
    expect(record).toHaveBeenCalledTimes(1)
  } finally {
    finish.mockRestore()
    record.mockRestore()
    fixture.manager.free()
  }
})

test('an existing passkey protects a new local key before activating the extension', async () => {
  const fixture = new ExtensionPasskeySetupFixture()
  const setup = spyOn(
    fixture.manager,
    'setup_invited_device_with_passkey_material',
  )
    .mockRejectedValueOnce(new Error('Rejected'))
    .mockImplementationOnce(async () => {
      fixture.events.push('protected')
    })
  const request: HandleSessionMessageArgs = {
    message: {
      type: ExtensionSessionMessageType.RecoverPasskey,
      payload: {
        credentialId: [1],
        userHandle: [2],
        prfOutput: [3],
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    },
    context: fixture.context(),
  }
  try {
    expect((await handleSessionMessage(request)).isErr()).toBe(true)
    expect(fixture.events).toEqual([])
    expect((await handleSessionMessage(request)).isOk()).toBe(true)
    expect(fixture.events).toEqual(['protected', 'activated'])
  } finally {
    setup.mockRestore()
    fixture.manager.free()
  }
})

test('returns failed setup when passkey association persistence fails', async () => {
  const fixture = new ExtensionPasskeySetupFixture()
  const finish = spyOn(
    fixture.manager,
    'finish_device_protection_with_mode',
  ).mockImplementation(async () => {
    fixture.events.push('protected')
  })
  const record = spyOn(
    fixture.manager,
    'record_extension_passkey_creation',
  ).mockImplementation(async () => {
    throw new Error('Association persistence rejected')
  })
  try {
    const outcome = await fixture.run()
    expect(outcome.isErr()).toBe(true)
    outcome.match(
      () => {
        throw new Error('Setup unexpectedly succeeded')
      },
      (failure) =>
        expect(failure.kind).toBe(SessionOperationFailureKind.Failed),
    )
    expect(outcome._unsafeUnwrapErr()).toMatchObject({
      stage: 'association-failed',
      failure: { kind: 'foreign', detail: { class: 'error' } },
    })
    expect(JSON.stringify(outcome._unsafeUnwrapErr())).not.toContain(
      'Association persistence rejected',
    )
    expect(fixture.events).toEqual(['protected'])
  } finally {
    finish.mockRestore()
    record.mockRestore()
    fixture.manager.free()
  }
})

test('generated recorder rejects an unprotected manager with a JavaScript error', async () => {
  const manager = new NookVaultManager()
  try {
    expect(
      manager.record_extension_passkey_creation('Extension passkey'),
    ).rejects.toBeInstanceOf(Error)
  } finally {
    manager.free()
  }
})

test('offscreen words stay spaced while the popup displays a hyphenated passphrase', async () => {
  // The WASM module retains connections by database name across manager
  // instances. Give this first-install test its own module and database.
  const runtime =
    await import('../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js?passphrase-setup')
  expect(runtime.NookVaultManager).not.toBe(NookVaultManager)
  const browser = {
    IDBDatabase,
    IDBFactory,
    IDBKeyRange,
    IDBOpenDBRequest,
    IDBRequest,
    IDBTransaction,
    indexedDB: new IDBFactory(),
  }
  const previous = Object.keys(browser).map((name) => ({
    name,
    descriptor: Object.getOwnPropertyDescriptor(globalThis, name),
  }))
  try {
    for (const [name, value] of Object.entries(browser)) {
      const property: PropertyDescriptor = { configurable: true, value }
      Object.defineProperty(globalThis, name, property)
    }
    const initializer: Parameters<typeof runtime.default>[0] = {
      module_or_path: await Bun.file(
        new URL(
          '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm',
          import.meta.url,
        ),
      ).arrayBuffer(),
    }
    await runtime.default(initializer)
    runtime.configure_vault_application(VaultApplication.Extension)
    const manager = new runtime.NookVaultManager()
    const pending = new ExtensionDevicePassphrase<NookDevicePassphraseSetup>()
    try {
      const words = await pending.begin(manager)
      expect(/^[a-z]+(?: [a-z]+){4}$/.test(words)).toBe(true)
      const response = { ok: true, words }
      const display = runtime.decode_device_passphrase_setup_response(response)
      expect(display === words.replaceAll(' ', '-')).toBe(true)
      const setup = pending.take()
      try {
        for (const entry of [words, display]) {
          expect(setup.check_entry(entry)).toBe(
            NookDevicePassphraseEntry.Matches,
          )
        }
      } finally {
        setup.free()
      }
    } finally {
      pending.cancel()
      manager.free()
    }
  } finally {
    for (const { name, descriptor } of previous) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor)
      else Reflect.deleteProperty(globalThis, name)
    }
  }
})

test('device passphrase setup expires even when its timer has not fired', async () => {
  const released: string[] = []
  const handle = {
    words: () => 'fixture',
    free: () => released.push('released'),
  }
  const manager = { begin_device_passphrase_setup: async () => handle }
  const pending = new ExtensionDevicePassphrase<typeof handle>()
  let now = 1_000
  const clock = spyOn(Date, 'now').mockImplementation(() => now)
  try {
    expect(await pending.begin(manager)).toBe('fixture')
    now += 5 * 60_000
    expect(() => pending.take()).toThrow()
    expect(released).toEqual(['released'])
    await pending.begin(manager)
    pending.cancel()
    expect(() => pending.take()).toThrow()
    expect(released).toEqual(['released', 'released'])
    await pending.begin(manager)
    expect(pending.take()).toBe(handle)
    expect(() => pending.take()).toThrow()
    expect(released).toEqual(['released', 'released'])
  } finally {
    pending.cancel()
    clock.mockRestore()
  }
})

test('only a successful Rust device passphrase unlock activates the extension session', async () => {
  const fixture = new ExtensionPasskeySetupFixture()
  const unlock = spyOn(
    fixture.manager,
    'unlock_device_protection_with_device_passphrase',
  )
    .mockRejectedValueOnce(new Error('Rejected'))
    .mockImplementationOnce(async () => {
      fixture.events.push('unlocked')
    })
  const request: HandleSessionMessageArgs = {
    message: {
      type: ExtensionSessionMessageType.UnlockDevicePassphrase,
      payload: {
        pin: 'fixture',
        queue: MESSAGE_DEFAULT_EXTENSION_SESSION_QUEUE,
      },
    },
    context: fixture.context(),
  }
  try {
    expect((await handleSessionMessage(request)).isErr()).toBe(true)
    expect(fixture.events).toEqual([])
    expect((await handleSessionMessage(request)).isOk()).toBe(true)
    expect(fixture.events).toEqual(['unlocked', 'activated'])
  } finally {
    unlock.mockRestore()
    fixture.manager.free()
  }
})
