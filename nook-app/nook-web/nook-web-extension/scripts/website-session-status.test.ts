import { RuntimeLoginSaveCaptureFixture } from './runtime-login-save-capture-fixture'
import {
  NookWebsiteLoginSaveDecision,
  type WebsiteLoginSaveOfferView,
} from '../src/lib/login-save-messages'
import { describe, expect, mock, spyOn, test } from 'bun:test'
import { ok } from 'neverthrow'
import { companionWasmReady } from '../../nook-web-shared/src/extension/companion-ready'
import { DeviceProtectionStatus } from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { WebsiteAuthenticatorResponseStatus } from '../src/lib/login-fill-messages'
import type { StoredExtensionPairingGrant } from '../src/background/pairing-grants'
import type { ExtensionSessionResponse } from '../src/offscreen/session'

await companionWasmReady

function authorizedWebsiteSender(): chrome.runtime.MessageSender {
  return {
    id: 'nook-extension',
    url: 'https://example.test/login',
    tab: {
      id: 42,
      index: 0,
      pinned: false,
      highlighted: false,
      windowId: 1,
      active: true,
      incognito: false,
      selected: true,
      discarded: false,
      autoDiscardable: true,
      frozen: false,
      lastAccessed: 0,
      groupId: -1,
    },
  }
}

const storedPasswordGrant: StoredExtensionPairingGrant = {
  vaultType: 'simple',
  vaultStoreId: 'store_abcdefghijk',
  deviceId: 'device-1',
  devicePublicKey: 'device-public-key',
  deviceSigningPublicKey: 'device-signing-key',
  vaultName: 'Personal',
  identityLabel: 'Personal',
  deviceLabel: 'Laptop',
  approvedAt: 1_786_320_000_000,
  scopes: ['password-filling'],
  syncProviderCount: 0,
  eventCount: 1,
  eventLogHeads: ['event-1'],
  lastLocalSyncAt: '2026-08-10T00:00:00Z',
}

describe('passive website session status transport', () => {
  test('accepts only complete successful locked and unlocked responses', async () => {
    Object.assign(globalThis, {
      __NOOK_SIMPLE_VAULT_URL__: 'https://simple.example.test/',
    })
    const { ExtensionSessionStatusAvailability, extensionPairingIdentity } =
      await import('../src/background/service-worker/pairing-identity')
    for (const malformed of [
      { ok: false, status: DeviceProtectionStatus.Passkey },
      { ok: true },
      { ok: true, status: 'future-protection-state' },
      { ok: true, status: DeviceProtectionStatus.Error },
      { ok: true, status: DeviceProtectionStatus.Loading },
      // Retired protection modes cannot act as locked or unlocked sessions.
      { ok: true, status: 2 },
      { ok: true, status: 4 },
      { ok: true, status: 5 },
      { ok: true, status: DeviceProtectionStatus.Unlocked },
    ]) {
      expect(
        extensionPairingIdentity.websiteSessionStatusTransport(malformed),
      ).toBe(ExtensionSessionStatusAvailability.Unavailable)
    }

    expect(
      extensionPairingIdentity.websiteSessionStatusTransport({
        ok: true,
        status: DeviceProtectionStatus.Passkey,
      }),
    ).toBe(ExtensionSessionStatusAvailability.Locked)

    expect(
      extensionPairingIdentity.websiteSessionStatusTransport({
        ok: true,
        status: DeviceProtectionStatus.Unlocked,
        device: {
          deviceId: 'device-1',
          devicePublicKey: 'device-public-key',
          deviceSigningPublicKey: 'device-signing-key',
        },
      }),
    ).toBe(ExtensionSessionStatusAvailability.Unlocked)
  })

  test('answers Locked without opening a Nook tab when available website grants find a locked session', async () => {
    Object.assign(globalThis, {
      __NOOK_SIMPLE_VAULT_URL__: 'https://simple.example.test/',
      chrome: { runtime: { id: 'nook-extension' } },
    })
    const { ExtensionSessionStatusAvailability, extensionPairingIdentity } =
      await import('../src/background/service-worker/pairing-identity')
    const { extensionSessionLifecycle } =
      await import('../src/background/service-worker/session-lifecycle')
    const grants = spyOn(
      extensionPairingIdentity,
      'passwordPairingGrants',
    ).mockResolvedValue([storedPasswordGrant])
    const sessionResponse: ExtensionSessionResponse = { ok: true }
    const status = spyOn(
      extensionPairingIdentity,
      'sendSessionMessage',
    ).mockResolvedValue(ok(sessionResponse))
    const sessionAvailability = spyOn(
      extensionPairingIdentity,
      'websiteSessionStatusTransport',
    ).mockReturnValue(ExtensionSessionStatusAvailability.Locked)
    const sender = authorizedWebsiteSender()
    const openLauncher = spyOn(
      extensionSessionLifecycle,
      'openCompanionLauncherBestEffort',
    )

    try {
      const response = await extensionPairingIdentity.availableWebsiteGrants({
        origin: 'https://example.test',
        sender,
        forbiddenReason: 'website-sender-not-authorized',
      })

      expect(response).toEqual({
        response: {
          ok: true,
          status: WebsiteAuthenticatorResponseStatus.Locked,
        },
      })
      expect(status).toHaveBeenCalledTimes(1)
      expect(sessionAvailability).toHaveBeenCalledWith(sessionResponse)
      // The site page opens the side panel from its click; the worker opens nothing.
      expect(openLauncher).not.toHaveBeenCalled()
    } finally {
      openLauncher.mockRestore()
      sessionAvailability.mockRestore()
      status.mockRestore()
      grants.mockRestore()
    }
  })
})

test('pending login save rejects missing password access but checks again after pairing', async () => {
  Object.assign(globalThis, {
    __NOOK_SIMPLE_VAULT_URL__: 'https://simple.example.test/',
    chrome: { runtime: { id: 'nook-extension' } },
  })
  const { websiteLoginSavePending } =
    await import('../src/background/service-worker/login-operations')
  const { extensionPairingIdentity } =
    await import('../src/background/service-worker/pairing-identity')
  const { extensionPairingGrantPolicyReady } =
    await import('../src/background/pairing-grants')
  const { decode_website_login_save_pending_response } =
    await import('../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js')
  const policy = await extensionPairingGrantPolicyReady
  const key = policy.pairingGrantStorageKey(storedPasswordGrant.vaultStoreId)
  const request: Parameters<typeof websiteLoginSavePending>[0] = {
    message: { payload: { origin: 'https://example.test' } },
    sender: { ...authorizedWebsiteSender(), frameId: 0 },
  }
  const read = spyOn(extensionPairingIdentity, 'getPairingStorage')
  const waiting: ExtensionSessionResponse = { ok: true, state: 'unavailable' }
  const session = spyOn(
    extensionPairingIdentity,
    'sendSessionMessage',
  ).mockResolvedValue(ok(waiting))
  try {
    const foreign: typeof request = {
      ...request,
      sender: { ...request.sender, url: 'https://foreign.test/login' },
    }
    expect(await websiteLoginSavePending(foreign)).toEqual({
      ok: false,
      reason: 'login-save-forbidden-origin',
    })
    expect(read).not.toHaveBeenCalled()
    read.mockRejectedValueOnce(new Error('storage read failed'))
    expect(websiteLoginSavePending(request)).rejects.toThrow(
      'storage read failed',
    )

    read.mockResolvedValueOnce({})
    const denied = await websiteLoginSavePending(request)
    expect(decode_website_login_save_pending_response(denied)).toEqual({
      ok: false,
      reason: 'login-vault-not-granted',
    })
    expect(session).not.toHaveBeenCalled()

    read.mockResolvedValueOnce({ [key]: storedPasswordGrant })
    expect(await websiteLoginSavePending(request)).toEqual(waiting)
    expect(session).toHaveBeenCalledTimes(1)
  } finally {
    session.mockRestore()
    read.mockRestore()
  }
})

test('a confirmed or possibly staged save wakes only the submitting frame', async () => {
  const sendMessage = mock(async () => ({ ok: true }))
  Object.assign(globalThis, {
    __NOOK_SIMPLE_VAULT_URL__: 'https://simple.example.test/',
    chrome: { runtime: { id: 'nook-extension' }, tabs: { sendMessage } },
  })
  const { websiteLoginSaveOffer, websiteLoginSavePending } =
    await import('../src/background/service-worker/login-operations')
  const { extensionPairingIdentity } =
    await import('../src/background/service-worker/pairing-identity')
  const origin = 'https://example.test'
  const submit = (url: string) => {
    const request: Parameters<typeof websiteLoginSaveOffer>[0] = {
      sender: {
        ...authorizedWebsiteSender(),
        url,
        frameId: 7,
        documentId: 'old-document',
      },
      message: {
        payload: {
          origin,
          username: 'fixture',
          password: 'fixture',
          capture: RuntimeLoginSaveCaptureFixture.capture(origin),
          capturedValues: ['fixture', 'fixture'],
        },
      },
    }
    return websiteLoginSaveOffer(request)
  }
  const staged: Omit<WebsiteLoginSaveOfferView, 'vaultName'> & { ok: true } = {
    ok: true,
    decision: NookWebsiteLoginSaveDecision.Create,
    offerId: 'offer-1',
    vaultStoreId: storedPasswordGrant.vaultStoreId,
    baseline: {
      source: 'SubmittedLogin',
      submitted_at: 1000,
      submitted_url: origin + '/login',
      captured_workflow: 0,
      initial_auth_fields: 'Present',
      controls: ['Sign in'],
    },
    selection: {
      kind: 'SubmittedLogin',
      username_field_index: { value: 0 },
      password_field_index: { value: 1 },
    },
  }
  const grants = spyOn(
    extensionPairingIdentity,
    'passwordPairingGrants',
  ).mockResolvedValue([storedPasswordGrant])
  const session = spyOn(
    extensionPairingIdentity,
    'sendSessionMessage',
  ).mockResolvedValue(ok(staged))
  try {
    expect((await submit('https://foreign.test')).kind).toBe('rejected')
    grants.mockResolvedValueOnce([])
    expect((await submit(origin)).kind).toBe('unavailable')
    expect(session).not.toHaveBeenCalled()
    const saved = {
      ok: true,
      decision: NookWebsiteLoginSaveDecision.AlreadySaved,
      secretId: 'saved',
    }
    session.mockResolvedValueOnce(ok(saved))
    expect((await submit(origin)).kind).toBe('not-required')
    expect(sendMessage).not.toHaveBeenCalled()
    const {
      ExtensionSessionTransportFailure,
      ExtensionSessionTransportFailureKind,
      ExtensionSessionReplyFailure,
    } = await import('../src/background/service-worker/session-document')
    const waiting: ExtensionSessionResponse = { ok: true, state: 'unavailable' }
    const destination: Parameters<typeof websiteLoginSavePending>[0] = {
      message: { payload: { origin } },
      sender: {
        ...authorizedWebsiteSender(),
        frameId: 7,
        documentId: 'new-document',
      },
    }
    session.mockResolvedValueOnce(ok(waiting))
    expect(await websiteLoginSavePending(destination)).toEqual(waiting)
    const preflight = new ExtensionSessionTransportFailure(
      ExtensionSessionTransportFailureKind.ResponseMissing,
    )
    session.mockResolvedValueOnce(preflight.toResult())
    expect((await submit(origin)).kind).toBe('rejected')
    expect(sendMessage).not.toHaveBeenCalled()
    const lost = new ExtensionSessionReplyFailure(
      ExtensionSessionTransportFailureKind.ResponseMissing,
    )
    session.mockResolvedValueOnce(lost.toResult())
    expect(await submit(origin)).toEqual({
      kind: 'rejected',
      reason: lost.kind,
    })
    expect(sendMessage).toHaveBeenCalledTimes(1)
    expect(sendMessage).toHaveBeenCalledWith(
      42,
      { type: 'nook:login-save-staged' },
      { frameId: 7 },
    )
    const recovered = { ok: true, state: 'available', offer: staged }
    session.mockResolvedValueOnce(ok(recovered))
    expect(await websiteLoginSavePending(destination)).toMatchObject({
      ok: true,
      state: 'available',
      offer: { offerId: staged.offerId },
    })
    sendMessage.mockClear()
    sendMessage.mockRejectedValueOnce(new Error('frame navigating'))
    const timer = spyOn(globalThis, 'setTimeout')
    try {
      expect((await submit(origin)).kind).toBe('offer-available')
      expect(sendMessage).toHaveBeenCalledTimes(1)
      expect(sendMessage).toHaveBeenCalledWith(
        42,
        { type: 'nook:login-save-staged' },
        { frameId: 7 },
      )
      expect(timer).not.toHaveBeenCalled()
    } finally {
      timer.mockRestore()
    }
  } finally {
    grants.mockRestore()
    session.mockRestore()
  }
})
