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
  const { autofillActivity, saveOfferState } =
    await import('../../../../nook-web-extension/src/content/autofill/state')
  const schedule = vi.spyOn(autofillActivity, 'pendingSaveChanged')
  const chromeFixture = {
    runtime: { id: 'nook-extension', onMessage: { addListener: () => {} } },
  }
  vi.stubGlobal('chrome', chromeFixture)
  const { routeAutofillMessage } =
    await import('../../../../nook-web-extension/src/content/autofill/message-router')
  const staged = (id = 'nook-extension') => {
    const acknowledge = vi.fn()
    routeAutofillMessage(
      { type: 'nook:login-save-staged' },
      { id },
      acknowledge,
    )
    return acknowledge
  }
  vi.useFakeTimers()
  return {
    send,
    authenticationRuntimeTransport,
    schedule,
    staged,
    autofillActivity,
    saveOfferState,
    loginSaveInteraction,
    lookup:
      loginSaveInteraction.loadPendingSaveOffer.bind(loginSaveInteraction),
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  vi.useRealTimers()
  document.body.replaceChildren()
})

async function rejectedSubmission(reason: string) {
  const page = await newDocument()
  expect((await page.lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  page.send.mockClear()
  const { decode_website_login_save_offer_response } =
    await import('../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js')
  const reply: Parameters<typeof decode_website_login_save_offer_response>[0] =
    {
      kind: 'rejected',
      reason,
    }
  const stage = vi
    .spyOn(
      page.authenticationRuntimeTransport,
      'sendLoginSaveOfferRuntimeMessage',
    )
    .mockImplementation(async () => {
      // The worker may wake the original document before its stage reply.
      await Promise.resolve()
      page.staged()
      return {
        kind: RuntimeMessageDeliveryKind.Delivered,
        response: decode_website_login_save_offer_response(reply),
      }
    })
  const form = document.createElement('form')
  form.innerHTML =
    '<input autocomplete="username" value="fixture"><input type="password" autocomplete="current-password" value="fixture">'
  document.body.append(form)
  const event = new SubmitEvent('submit')
  const trust: PropertyDescriptor = { value: true }
  Object.defineProperty(event, 'isTrusted', trust)
  form.dispatchEvent(event)
  await page.loginSaveInteraction.captureSubmission(event)
  expect(stage).toHaveBeenCalledTimes(1)
  form.remove()
  page.loginSaveInteraction.resetPendingSaveLookup()
  page.staged()
  page.send.mockResolvedValue(available)
  return page
}

test.each([
  'extension-session-response-missing',
  'extension-session-delivery-failed',
  'extension-session-document-closed',
])(
  'a lost staging reply (%s) cannot turn a local capture into navigation evidence',
  async (reason) => {
    const page = await rejectedSubmission(reason)
    expect((await page.lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
    expect(page.send).not.toHaveBeenCalled()
    expect(page.schedule).not.toHaveBeenCalled()
    vi.useRealTimers()
    vi.unstubAllGlobals()
    const fresh = await newDocument()
    // The frame had no receiver while navigating. No second signal is needed.
    fresh.send.mockResolvedValue(available)
    expect(await fresh.lookup()).toEqual({
      kind: PendingSaveOfferLoadKind.Loaded,
      offer,
    })
    expect(fresh.send).toHaveBeenCalledTimes(1)
  },
)

test('a definitive staging rejection preserves navigation recovery', async () => {
  const page = await rejectedSubmission('login-save-forbidden-origin')
  expect((await page.lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(page.send).toHaveBeenCalledTimes(1)
})

test('a delayed staging signal wakes a quiet document once, with no timer or mutation polling', async () => {
  const { lookup, send, staged, schedule } = await newDocument()
  for (let i = 0; i < 20; i++) {
    expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
    await vi.advanceTimersByTimeAsync(400)
  }
  expect(send).toHaveBeenCalledTimes(1)
  expect(staged('foreign-extension')).not.toHaveBeenCalled()
  expect(schedule).not.toHaveBeenCalled()
  send.mockResolvedValue(available)
  expect(staged()).toHaveBeenCalledWith({ ok: true })
  staged()
  expect(schedule).toHaveBeenCalledTimes(1)
  expect(await lookup()).toEqual({
    kind: PendingSaveOfferLoadKind.Loaded,
    offer,
  })
  expect(send).toHaveBeenCalledTimes(2)
})

function deferredDelivery() {
  let resolve: (value: PendingDelivery) => void = () => {
    throw new Error('pending delivery was not initialized')
  }
  const promise = new Promise<PendingDelivery>((complete) => {
    resolve = complete
  })
  return { promise, resolve }
}

test('an old empty reply cannot retire a newer read triggered during navigation', async () => {
  const { lookup, send, staged, schedule, autofillActivity } =
    await newDocument()
  const first = deferredDelivery()
  const second = deferredDelivery()
  send.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
  const interrupted = lookup()
  const joined = lookup()
  const previous = autofillActivity.sequence
  staged()
  staged()
  expect(autofillActivity.sequence).toBeGreaterThan(previous)
  expect(schedule).toHaveBeenCalledTimes(1)
  const latest = lookup()
  first.resolve(absent)
  expect((await interrupted).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect((await joined).kind).toBe(PendingSaveOfferLoadKind.Absent)
  second.resolve(available)
  expect(await latest).toEqual({ kind: PendingSaveOfferLoadKind.Loaded, offer })
  expect(send).toHaveBeenCalledTimes(2)
})

test('a stale successful scan leaves the offer available for a fresh authorized read', async () => {
  const { lookup, send, staged, saveOfferState } = await newDocument()
  staged()
  send.mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  saveOfferState.dismissedOfferIds.add(offer.offerId)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect(send).toHaveBeenCalledTimes(3)
})

test('an unavailable transport still accepts a subsequent staging wake', async () => {
  const { lookup, send, staged, schedule } = await newDocument()
  const failed: PendingDelivery = {
    kind: RuntimeMessageDeliveryKind.Unavailable,
  }
  send.mockResolvedValueOnce(failed)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  send.mockResolvedValue(available)
  staged()
  expect(schedule).toHaveBeenCalledTimes(1)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
})

test('a missing offscreen reply after staging retries only on the next scan', async () => {
  const { lookup, send, staged, schedule } = await newDocument()
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  staged()
  const missing: PendingDelivery = {
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: { ok: false, reason: 'extension-session-response-missing' },
  }
  send.mockResolvedValueOnce(missing).mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  await vi.advanceTimersByTimeAsync(8000)
  expect(send).toHaveBeenCalledTimes(2)
  expect(schedule).toHaveBeenCalledTimes(1)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(send).toHaveBeenCalledTimes(3)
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
  const { lookup, send, loginSaveInteraction } = await newDocument()
  const denied: PendingDelivery = {
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: { ok: false, reason: 'login-vault-not-granted' },
  }
  send.mockResolvedValueOnce(denied)
  const first = lookup()
  await vi.advanceTimersByTimeAsync(8000)
  expect((await first).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect(send).toHaveBeenCalledTimes(1)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Absent)
  expect(send).toHaveBeenCalledTimes(1)
  loginSaveInteraction.resetPendingSaveLookup()
  send.mockResolvedValue(available)
  expect((await lookup()).kind).toBe(PendingSaveOfferLoadKind.Loaded)
  expect(send).toHaveBeenCalledTimes(2)
})
