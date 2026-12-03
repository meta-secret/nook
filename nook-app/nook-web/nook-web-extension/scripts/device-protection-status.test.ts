import initNookWasm from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { beforeAll, describe, expect, mock, test } from 'bun:test'
import {
  DeviceProtectionStatus,
  ExtensionSessionRuntimeClosed,
  extensionWasmRuntime,
} from '../src/lib/nook-wasm'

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

  test('rejects malformed unlocked device identity', async () => {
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

  test('rejects empty unlocked device identity fields', async () => {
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
