import initNookWasm from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { beforeAll, describe, expect, mock, test } from 'bun:test'
import {
  DeviceMode,
  DeviceProtectionStatus,
  ExtensionSessionRuntimeClosed,
  extensionWasmRuntime,
} from '../src/lib/nook-wasm'

import { PasskeyCeremonyFailure } from '../src/lib/passkey-ceremony-error'
import {
  DeviceProtectionFailureMap,
  DeviceProtectionFailureKind,
  type DeviceProtectionFailureRequest,
} from '../src/popup/device-protection-ceremony'
import { I18N_KEYS } from '../../nook-web-shared/src/generated/i18n-keys'
import { SessionOperationFailureKind } from '../src/lib/session-operation-queue'
import { retryClosedExtensionSessionOnce } from '../src/lib/extension-runtime-retry'
import { ExtensionRuntimeRequestType } from '../src/lib/extension-runtime-request-type'
import { ExtensionSessionMessageType } from '../src/lib/extension-session-message-type'
import { ExtensionSessionTransportFailureKind } from '../src/lib/extension-session-document'

beforeAll(async () => {
  await initNookWasm({
    module_or_path: await Bun.file(
      new URL(
        '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm',
        import.meta.url,
      ),
    ).arrayBuffer(),
  })
})

function installSessionResponses(responses: unknown[]): void {
  const runtime = {
    sendMessage: (...parameters: [unknown, (response: unknown) => void]) => {
      parameters[1](responses.shift())
    },
  }
  Object.assign(globalThis, { chrome: { runtime } })
}

type StatusReply = [] | [unknown]

type StatusDelivery = {
  name: string
  deliver: (
    callback: (...reply: StatusReply) => void,
    reply: StatusReply,
  ) => void
}

const callbackArguments: StatusDelivery = {
  name: 'original callback arguments',
  deliver: (callback, reply) => callback(...reply),
}

const callbackPayload: StatusDelivery = {
  name: 'one callback argument',
  deliver: (callback, reply) => callback(reply[0]),
}

function observeStatusHost(
  responses: StatusReply[],
  hosts: unknown[],
  delivery = callbackArguments,
) {
  const runtime = {
    ContextType: { OFFSCREEN_DOCUMENT: 'OFFSCREEN_DOCUMENT' },
    getURL: (path: string) => `chrome-extension://nook/${path}`,
    getContexts: mock(async () => hosts),
    sendMessage: mock(
      (...parameters: [{ type: string }, (...reply: StatusReply) => void]) => {
        const reply = responses.shift()
        if (!reply) throw new Error('Unexpected extension status request')
        delivery.deliver(parameters[1], reply)
      },
    ),
  }
  Object.assign(globalThis, { chrome: { runtime } })
  return runtime
}

describe('extensionDeviceProtectionStatus', () => {
  test('can re-open a missing host after an acknowledged startup transport failure', async () => {
    const runtime = observeStatusHost(
      [
        [
          {
            ok: false,
            reason: ExtensionSessionTransportFailureKind.CreationFailed,
          },
        ],
        [{ ok: true }],
        [{ ok: true, status: DeviceProtectionStatus.Passkey }],
      ],
      [],
    )
    const read = () => extensionWasmRuntime.extensionDeviceProtectionStatus()
    expect(await retryClosedExtensionSessionOnce(read)).toBe(
      DeviceProtectionStatus.Passkey,
    )
    expect(
      runtime.sendMessage.mock.calls.map(([message]) => message.type),
    ).toEqual([
      ExtensionRuntimeRequestType.EnsureRuntime,
      ExtensionRuntimeRequestType.EnsureRuntime,
      ExtensionSessionMessageType.Status,
    ])
  })

  for (const delivery of [callbackArguments, callbackPayload]) {
    test(`rereads only status after host loss with ${delivery.name}`, async () => {
      const runtime = observeStatusHost(
        [
          [{ ok: true }],
          [],
          [{ ok: true }],
          [{ ok: true, status: DeviceProtectionStatus.Passkey }],
        ],
        [],
        delivery,
      )
      const read = () => extensionWasmRuntime.extensionDeviceProtectionStatus()
      expect(await retryClosedExtensionSessionOnce(read)).toBe(
        DeviceProtectionStatus.Passkey,
      )
      expect(runtime.getContexts).toHaveBeenCalledWith({
        contextTypes: ['OFFSCREEN_DOCUMENT'],
        documentUrls: ['chrome-extension://nook/offscreen/session.html'],
      })
      expect(
        runtime.sendMessage.mock.calls.map(([message]) => message.type),
      ).toEqual([
        ExtensionRuntimeRequestType.EnsureRuntime,
        ExtensionSessionMessageType.Status,
        ExtensionRuntimeRequestType.EnsureRuntime,
        ExtensionSessionMessageType.Status,
      ])
    })

    test(`preserves a missing reply from an existing host with ${delivery.name}`, async () => {
      const runtime = observeStatusHost([[{ ok: true }], []], [{}], delivery)
      const failure = await retryClosedExtensionSessionOnce(() =>
        extensionWasmRuntime.extensionDeviceProtectionStatus(),
      ).catch((failure: unknown) => failure)
      expect(failure).toEqual(
        new Error('Extension session returned no response.'),
      )
      expect(runtime.sendMessage).toHaveBeenCalledTimes(2)
    })
  }

  test.each([
    false,
    { ok: false, error: 'denied' },
    { ok: true, status: 'malformed' },
  ])(
    'does not reopen the host after an explicit or malformed status response',
    async (response) => {
      const runtime = observeStatusHost([[{ ok: true }], [response]], [])
      const failure = await retryClosedExtensionSessionOnce(() =>
        extensionWasmRuntime.extensionDeviceProtectionStatus(),
      ).catch((failure: unknown) => failure)
      expect(failure).toBeInstanceOf(Error)
      expect(runtime.getContexts).not.toHaveBeenCalled()
      expect(runtime.sendMessage).toHaveBeenCalledTimes(2)
    },
  )

  test('identifies a concurrent session close during startup', async () => {
    installSessionResponses([
      { ok: false, reason: 'extension-session-document-closed' },
    ])

    expect(
      extensionWasmRuntime.extensionDeviceProtectionStatus(),
    ).rejects.toBeInstanceOf(ExtensionSessionRuntimeClosed)
  })
  test('rejects an unrecognized status from the extension session', async () => {
    const responses: unknown[] = [
      { ok: true },
      { ok: true, status: 'future-protection-state' },
    ]
    installSessionResponses(responses)

    let rejected = false
    try {
      await extensionWasmRuntime.extensionDeviceProtectionStatus()
    } catch (failure) {
      rejected = true
      expect(failure).toBeInstanceOf(Error)
    }
    expect(rejected).toBe(true)
  })

  test('rejects malformed unlocked device keyring', async () => {
    const responses: unknown[] = [
      { ok: true },
      {
        ok: true,
        status: DeviceProtectionStatus.Unlocked,
        device: { deviceId: 'device-without-public-keys' },
      },
    ]
    installSessionResponses(responses)

    let rejected = false
    try {
      await extensionWasmRuntime.extensionSessionDevice()
    } catch (failure) {
      rejected = true
      expect(failure).toBeInstanceOf(Error)
    }
    expect(rejected).toBe(true)
  })

  test('rejects empty unlocked device keyring fields', async () => {
    const responses: unknown[] = [
      { ok: true },
      {
        ok: true,
        status: DeviceProtectionStatus.Unlocked,
        device: {
          deviceId: '',
          devicePublicKey: 'public-key',
          deviceSigningPublicKey: 'signing-key',
        },
      },
    ]
    installSessionResponses(responses)

    let rejected = false
    try {
      await extensionWasmRuntime.extensionSessionDevice()
    } catch (failure) {
      rejected = true
      expect(failure).toBeInstanceOf(Error)
    }
    expect(rejected).toBe(true)
  })
})

test.each([2, 4, 5])(
  'retired device status %i never reaches setup or unlock',
  async (status) => {
    const runtime = observeStatusHost(
      [[{ ok: true }], [{ ok: true, status }]],
      [],
    )
    let rejected = false
    try {
      await extensionWasmRuntime.extensionDeviceProtectionStatus()
    } catch (failure) {
      rejected = true
      expect(failure).toBeInstanceOf(Error)
    }
    expect(rejected).toBe(true)
    expect(
      runtime.sendMessage.mock.calls.map(([message]) => message.type),
    ).toEqual([
      ExtensionRuntimeRequestType.EnsureRuntime,
      ExtensionSessionMessageType.Status,
    ])
  },
)

test('word PIN requests release their message copies on success and refusal', async () => {
  const device = {
    deviceId: 'device',
    devicePublicKey: 'public',
    deviceSigningPublicKey: 'signing',
  }
  const replies: StatusReply[] = [
    [{ ok: true }],
    [{ ok: true, status: DeviceProtectionStatus.WordPin }],
    [{ ok: true }],
    [{ ok: false, error: SessionOperationFailureKind.Failed }],
    [{ ok: true }],
    [{ ok: true, device }],
  ]
  const runtime = observeStatusHost(replies, [])
  expect(await extensionWasmRuntime.extensionDeviceProtectionStatus()).toBe(
    DeviceProtectionStatus.WordPin,
  )
  const rejected = await extensionWasmRuntime
    .unlockWordPin('wrong')
    .catch((failure: unknown) => failure)
  expect(rejected).toBeInstanceOf(Error)
  expect(runtime.sendMessage.mock.calls.at(-1)?.[0]).toMatchObject({
    type: ExtensionSessionMessageType.UnlockWordPin,
    payload: { pin: '' },
  })
  expect(await extensionWasmRuntime.finishWordPinSetup('fixture')).toEqual(
    device,
  )
  expect(runtime.sendMessage.mock.calls.at(-1)?.[0]).toMatchObject({
    type: ExtensionSessionMessageType.FinishWordPinSetup,
    payload: { pin: '' },
  })
})

test('passkey success and refusal release the browser and message copies of the PRF', async () => {
  const output = new Uint8Array(32).fill(19)
  let first: ArrayBuffer | ArrayBufferView = output.buffer
  class Assertion {
    getClientExtensionResults() {
      return { prf: { results: { first } } }
    }
  }
  const globals = {
    window: { isSecureContext: true, PublicKeyCredential: Assertion },
    PublicKeyCredential: Assertion,
    navigator: { credentials: { get: async () => new Assertion() } },
  }
  const original = Object.keys(globals).map((name) => ({
    name,
    descriptor: Object.getOwnPropertyDescriptor(globalThis, name),
  }))
  try {
    for (const [name, value] of Object.entries(globals)) {
      const descriptor: PropertyDescriptor = { configurable: true, value }
      Object.defineProperty(globalThis, name, descriptor)
    }
    const material = {
      credentialId: [1],
      prfInput: Array.from(new Uint8Array(32).fill(7)),
    }
    const device = {
      deviceId: 'device',
      devicePublicKey: 'public',
      deviceSigningPublicKey: 'signing',
    }
    const replies: StatusReply[] = [
      [{ ok: true }],
      [{ ok: true, material }],
      [{ ok: true }],
      [{ ok: true, device }],
    ]
    const runtime = observeStatusHost(replies, [])

    expect(await extensionWasmRuntime.unlockExtensionPasskey()).toEqual(device)
    expect(output).toEqual(new Uint8Array(32))
    expect(runtime.sendMessage.mock.calls.at(-1)?.[0]).toMatchObject({
      type: ExtensionSessionMessageType.UnlockPasskey,
      payload: { prfOutput: [] },
    })
    const padded = new Uint8Array(34).fill(19)
    first = padded.subarray(1, 33)
    const cause = {
      kind: 'crypto',
      detail: { kind: 'deviceKeyProtection', detail: 'decrypt' },
    } as const
    const stage = ExtensionSessionMessageType.UnlockPasskey
    replies.push(
      [{ ok: true }],
      [{ ok: true, material }],
      [{ ok: true }],
      [{ ok: false, error: SessionOperationFailureKind.Failed, stage, cause }],
    )
    const rejected = await extensionWasmRuntime
      .unlockExtensionPasskey()
      .catch((failure: unknown) => failure)
    expect(rejected).toMatchObject({ stage, failure: cause })
    const request: DeviceProtectionFailureRequest = {
      operation: 'unlock',
      reported: PasskeyCeremonyFailure.reported(rejected),
    }
    expect(DeviceProtectionFailureMap.from(request)).toEqual({
      kind: DeviceProtectionFailureKind.Message,
      message: I18N_KEYS.DeviceProtectionPasskeyUnlockFailed,
    })
    expect(padded.subarray(1, 33)).toEqual(new Uint8Array(32))
    expect([padded[0], padded[33]]).toEqual([19, 19])
    expect(runtime.sendMessage.mock.calls.at(-1)?.[0]).toMatchObject({
      type: stage,
      payload: { prfOutput: [] },
    })
  } finally {
    for (const { name, descriptor } of original) {
      switch (true) {
        case !!descriptor:
          Object.defineProperty(globalThis, name, descriptor)
          break
        case true:
          Reflect.deleteProperty(globalThis, name)
      }
    }
  }
})

test('a locked session survives transport without parsing exception text', async () => {
  installSessionResponses([
    { ok: true },
    { ok: false, error: SessionOperationFailureKind.Locked },
  ])
  const rejected = await extensionWasmRuntime
    .unlockExtensionPasskey()
    .catch((cause: unknown) => cause)
  const request: DeviceProtectionFailureRequest = {
    operation: 'unlock',
    reported: PasskeyCeremonyFailure.reported(rejected),
  }
  expect(DeviceProtectionFailureMap.from(request)).toEqual({
    kind: DeviceProtectionFailureKind.Message,
    message: I18N_KEYS.ExtensionSetupSessionBusyRetry,
  })
})

test('an insecure page blocks both passkey operations before checking API availability', async () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, 'window')
  const insecure: PropertyDescriptor = {
    configurable: true,
    value: { isSecureContext: false },
  }
  Object.defineProperty(globalThis, 'window', insecure)
  try {
    const bytes = Array.from({ length: 32 }, () => 7)
    installSessionResponses([
      { ok: true },
      { ok: true, setup: { userHandle: bytes, prfInput: bytes } },
    ])
    const setup: Parameters<
      typeof extensionWasmRuntime.createExtensionPasskey
    >[0] = {
      passkeyLabel: 'test',
      deviceMode: DeviceMode.Standard,
    }
    const operations = {
      create: () => extensionWasmRuntime.createExtensionPasskey(setup),
      recover: () => extensionWasmRuntime.recoverExtensionPasskey(),
    }
    for (const operation of ['create', 'recover'] as const) {
      const reported = await operations[operation]().catch((cause: unknown) =>
        PasskeyCeremonyFailure.reported(cause),
      )
      expect(reported).toEqual({
        kind: 'refusal',
        detail: { kind: 'passkey', detail: 'ceremonyBlocked' },
      })
      if ('deviceId' in reported)
        throw new Error('An insecure ceremony must fail')
      const request: DeviceProtectionFailureRequest = { operation, reported }
      expect(DeviceProtectionFailureMap.from(request)).toEqual({
        kind: DeviceProtectionFailureKind.Message,
        message: I18N_KEYS.DeviceProtectionPasskeyBlocked,
      })
    }
  } finally {
    if (original) Object.defineProperty(globalThis, 'window', original)
    else Reflect.deleteProperty(globalThis, 'window')
  }
})

test('session admission retains only a known setup stage and the typed cause', () => {
  const cause = { kind: 'foreign', detail: { class: 'error' } } as const
  const response = {
    ok: false,
    error: SessionOperationFailureKind.Failed,
    stage: 'association-failed',
    cause,
  }
  expect(PasskeyCeremonyFailure.session(response)).toMatchObject({
    stage: response.stage,
    failure: cause,
  })
  const untrusted = { ...response, stage: 'private account' }
  const failure = PasskeyCeremonyFailure.session(untrusted)
  expect(JSON.stringify(failure)).not.toContain(untrusted.stage)
  expect(PasskeyCeremonyFailure.reported(failure)).toEqual(cause)
})
