import { afterEach, expect, test, vi } from 'vitest'
import { RuntimeMessageDeliveryKind } from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'
import { NookWebsiteLoginSaveDecision } from '../../../../nook-web-extension/src/lib/login-save-messages'
import { PendingSaveOfferLoadKind } from '../../../../nook-web-extension/src/content/autofill/login-save'
import type { WebsiteLoginSaveOfferView } from '../../../../nook-web-extension/src/lib/login-save-messages'
import type { authenticationRuntimeTransport } from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'

type PendingDelivery = Awaited<
  ReturnType<
    typeof authenticationRuntimeTransport.sendLoginSavePendingRuntimeMessage
  >
>
const absent: PendingDelivery = {
  kind: RuntimeMessageDeliveryKind.Delivered,
  response: { ok: true, state: 'unavailable' },
}
const offer: WebsiteLoginSaveOfferView = {
  offerId: 'previous-document',
  vaultStoreId: 'vault',
  vaultName: 'Local',
  decision: NookWebsiteLoginSaveDecision.Create,
  baseline: {
    source: 'SubmittedLogin',
    submitted_at: 1000,
    submitted_url: location.origin + '/login',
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
const available: PendingDelivery = {
  kind: RuntimeMessageDeliveryKind.Delivered,
  response: { ok: true, state: 'available', offer },
}

async function newDocument() {
  vi.resetModules()
  // The test document uses the direct classifier. Resetting modules also
  // discards the WASM instance initialized by the shared test setup.
  const { companionWasmReady } =
    await import('../../../../nook-web-shared/src/extension/companion-ready')
  await companionWasmReady
  const { loginSaveInteraction } =
    await import('../../../../nook-web-extension/src/content/autofill/login-save')
  const { authenticationRuntimeTransport } =
    await import('../../../../nook-web-extension/src/content/autofill/runtime-message-adapter')
  const send = vi
    .spyOn(authenticationRuntimeTransport, 'sendLoginSavePendingRuntimeMessage')
    .mockResolvedValue(absent)
  vi.useFakeTimers()
  return {
    send,
    lookup:
      loginSaveInteraction.loadPendingSaveOffer.bind(loginSaveInteraction),
  }
}

afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
  document.body.replaceChildren()
})

test('a later scan receives the same late navigation offer as the interrupted scan', async () => {
  const { lookup, send } = await newDocument()
  const interrupted = lookup()
  await vi.advanceTimersByTimeAsync(400)
  const latest = lookup()
  send.mockResolvedValue(available)
  await vi.advanceTimersByTimeAsync(250)
  expect(send).toHaveBeenCalledTimes(3)
  for (const result of await Promise.all([interrupted, latest])) {
    expect(result).toEqual({ kind: PendingSaveOfferLoadKind.Loaded, offer })
  }
})

test('busy pages share one bounded navigation window and later scans can still find new offers', async () => {
  const { lookup, send } = await newDocument()
  const scans = []
  for (let i = 0; i < 20; i++) {
    scans.push(lookup())
    await vi.advanceTimersByTimeAsync(400)
  }
  expect(send).toHaveBeenCalledTimes(33)
  for (const result of await Promise.all(scans)) {
    expect(result.kind).toBe(PendingSaveOfferLoadKind.Absent)
  }
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  send.mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(send).toHaveBeenCalledTimes(35)
})

test('a login form added during navigation ends the wait on the next probe', async () => {
  const { lookup, send } = await newDocument()
  const first = lookup()
  await vi.advanceTimersByTimeAsync(100)
  document.body.innerHTML =
    '<form><input type="password" autocomplete="current-password"></form>'
  const latest = lookup()
  await vi.advanceTimersByTimeAsync(250)
  expect((await latest).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect((await first).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect(send).toHaveBeenCalledTimes(2)
})

test('a failed lookup releases all waiting scans without retaining the failure', async () => {
  const { lookup, send } = await newDocument()
  send.mockRejectedValueOnce(new Error('transport closed'))
  const first = lookup()
  const latest = lookup()
  await expect(first).rejects.toThrow('transport closed')
  await expect(latest).rejects.toThrow('transport closed')
  send.mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(send).toHaveBeenCalledTimes(2)
})

test('a missing password grant stops polling without suppressing offers after pairing', async () => {
  const { lookup, send } = await newDocument()
  const denied: PendingDelivery = {
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: { ok: false, reason: 'login-vault-not-granted' },
  }
  send.mockResolvedValueOnce(denied)
  const first = lookup()
  await vi.advanceTimersByTimeAsync(8000)
  expect((await first).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect(send).toHaveBeenCalledTimes(1)
  send.mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(send).toHaveBeenCalledTimes(2)
})
