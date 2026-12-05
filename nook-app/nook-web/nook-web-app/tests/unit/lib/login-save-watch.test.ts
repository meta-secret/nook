import {
  authenticationRuntimeTransport,
  RuntimeMessageDeliveryKind,
} from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { LoginSaveOutcomeSensor } from '../../../../nook-web-extension/src/content/autofill/login-save-outcome-sensor'
import { loginSaveInteraction } from '../../../../nook-web-extension/src/content/autofill/login-save'
import {
  saveOfferState,
  SavePageWatchKind,
  SaveOfferDisplayKind,
} from '../../../../nook-web-extension/src/content/autofill/state'
import {
  authenticationOutcomeObservation,
  AuthenticationOutcomeReadKind,
} from '../../../../nook-web-extension/src/content/autofill/authentication-outcome-observation'
import {
  NookWebsiteLoginSaveDecision,
  type WebsiteLoginSaveOfferView,
} from '../../../../nook-web-extension/src/lib/login-save-messages'
import {
  AuthenticationOutcomeVerdict,
  type LoginSaveCommitEvidence,
  type LoginSaveOutcomeDecision,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

const offer: WebsiteLoginSaveOfferView = {
  offerId: 'watch',
  vaultStoreId: 'vault',
  vaultName: 'Local',
  decision: NookWebsiteLoginSaveDecision.Create,
  baseline: {
    source: 'SubmittedLogin',
    submitted_at: 1000,
    submitted_url: location.href,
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
const observation = {
  navigatedAwayFromAuthPath: true,
  authFieldsPresent: false,
  successMarkerPresent: false,
  errorMarkerPresent: false,
  sameDocumentMutation: false,
  inIframe: false,
  elapsedMs: 1000,
}
const submitted: LoginSaveCommitEvidence = {
  kind: 'SubmittedLogin',
  observation: {
    observation,
    captured_workflow: 0,
    submission: 'Captured',
    origin: 'SameOrigin',
    initial_auth_fields: 'Present',
    transition: 'DocumentNavigation',
    checkpoint: 'Clear',
    no_auth_elapsed_ms: 1000,
    baseline_controls: [],
    current_controls: [],
  },
}

function deferred<T>() {
  let resolve: (value: T) => void = () => {
    throw new Error('Missing resolver')
  }
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}

function fixture() {
  const collect = vi
    .spyOn(LoginSaveOutcomeSensor.prototype, 'collect')
    .mockResolvedValue(submitted)
  const eligibility = vi
    .spyOn(LoginSaveOutcomeSensor.prototype, 'eligibility')
    .mockResolvedValue({ eligibility: 'Waiting' })
  const render = vi
    .spyOn(loginSaveInteraction, 'renderSaveOfferWidget')
    .mockResolvedValue(true)
  return { collect, eligibility, render }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(1000)
})
afterEach(() => {
  loginSaveInteraction.stopPendingSaveWatch()
  saveOfferState.clearActiveOffer()
  saveOfferState.dismissedOfferIds.clear()
  vi.restoreAllMocks()
  vi.useRealTimers()
  document.body.replaceChildren()
  const state: Record<string, never> = {}
  history.replaceState(state, '', '/')
})

test('mutations during collection coalesce and skip eligibility on stale evidence', async () => {
  const { collect, eligibility } = fixture()
  const pending = deferred<LoginSaveCommitEvidence>()
  collect.mockReturnValueOnce(pending.promise)
  loginSaveInteraction.beginPendingSaveWatch(offer)
  for (let i = 0; i < 12; i++) {
    document.body.textContent = String(i)
    await Promise.resolve()
  }
  await vi.advanceTimersByTimeAsync(750)
  expect(collect).toHaveBeenCalledTimes(1)
  pending.resolve(submitted)
  await vi.advanceTimersByTimeAsync(0)
  expect(collect).toHaveBeenCalledTimes(2)
  expect(eligibility).toHaveBeenCalledTimes(1)
})

test.each(['mutation', 'navigation'])(
  'a %s invalidates a delayed eligible reply',
  async (change) => {
    const { eligibility, render } = fixture()
    const pending = deferred<LoginSaveOutcomeDecision>()
    eligibility.mockReturnValueOnce(pending.promise)
    loginSaveInteraction.beginPendingSaveWatch(offer)
    await vi.advanceTimersByTimeAsync(0)
    if (change === 'mutation')
      document.body.append(document.createElement('input'))
    else {
      const state: Record<string, never> = {}
      history.replaceState(state, '', '/new')
    }
    pending.resolve({ eligibility: 'Eligible' })
    await vi.advanceTimersByTimeAsync(0)
    expect(render).not.toHaveBeenCalled()
    expect(eligibility).toHaveBeenCalledTimes(2)
    expect(saveOfferState.display.kind).toBe(SaveOfferDisplayKind.Hidden)
  },
)

test('polling observes time-only changes without invalidating slow eligibility', async () => {
  const { collect, eligibility, render } = fixture()
  const pending = deferred<LoginSaveOutcomeDecision>()
  eligibility
    .mockResolvedValueOnce({ eligibility: 'Waiting' })
    .mockReturnValueOnce(pending.promise)
  loginSaveInteraction.beginPendingSaveWatch(offer)
  await vi.advanceTimersByTimeAsync(900)
  expect(collect).toHaveBeenCalledTimes(2)
  pending.resolve({ eligibility: 'Eligible' })
  await vi.advanceTimersByTimeAsync(0)
  expect(render).toHaveBeenCalledTimes(1)
  expect(vi.getTimerCount()).toBe(0)
})

test('late explicit success cannot stop a replacement with the same offer ID', async () => {
  const { collect, render } = fixture()
  collect.mockResolvedValueOnce({ kind: 'ExplicitAuthentication', observation })
  const pending =
    deferred<
      Awaited<
        ReturnType<
          typeof authenticationOutcomeObservation.classifyOutcomeEvidence
        >
      >
    >()
  vi.spyOn(
    authenticationOutcomeObservation,
    'classifyOutcomeEvidence',
  ).mockReturnValueOnce(pending.promise)
  loginSaveInteraction.beginPendingSaveWatch(offer)
  await vi.advanceTimersByTimeAsync(0)
  loginSaveInteraction.beginPendingSaveWatch({ ...offer })
  const replacement = saveOfferState.watch
  pending.resolve({
    kind: AuthenticationOutcomeReadKind.Available,
    verdict: {
      verdict: AuthenticationOutcomeVerdict.Sufficient,
      allowsCredentialCommit: true,
    },
  })
  await vi.advanceTimersByTimeAsync(0)
  expect(saveOfferState.watch).toBe(replacement)
  expect(render).not.toHaveBeenCalled()
})

test('a stalled request is detached and cannot publish a late decision', async () => {
  const { collect, eligibility, render } = fixture()
  const pending = deferred<LoginSaveOutcomeDecision>()
  eligibility.mockReturnValueOnce(pending.promise)
  loginSaveInteraction.beginPendingSaveWatch(offer)
  await vi.advanceTimersByTimeAsync(17000)
  expect(collect).toHaveBeenCalledTimes(1)
  expect(vi.getTimerCount()).toBe(0)
  expect(saveOfferState.watch.kind).toBe(SavePageWatchKind.Idle)
  pending.resolve({ eligibility: 'Eligible' })
  await vi.advanceTimersByTimeAsync(0)
  expect(render).not.toHaveBeenCalled()
})

test.each(['collect', 'eligibility', 'unavailable verdict', 'dismissal'])(
  'a failed %s ends monitoring without publishing or repeatedly reading the offer',
  async (step) => {
    const { collect, eligibility, render } = fixture()
    const closed = new Error('unavailable transport')
    switch (step) {
      case 'collect':
        collect.mockRejectedValueOnce(closed)
        break
      case 'eligibility':
        eligibility.mockRejectedValueOnce(closed)
        break
      case 'unavailable verdict':
        collect.mockResolvedValueOnce({
          kind: 'ExplicitAuthentication',
          observation,
        })
        vi.spyOn(
          authenticationOutcomeObservation,
          'classifyOutcomeEvidence',
        ).mockResolvedValueOnce({
          kind: AuthenticationOutcomeReadKind.Unavailable,
        })
        break
      case 'dismissal':
        eligibility.mockResolvedValueOnce({ eligibility: 'Expired' })
        vi.spyOn(
          authenticationRuntimeTransport,
          'sendLoginSaveActionRuntimeMessage',
        ).mockRejectedValueOnce(closed)
        break
    }
    loginSaveInteraction.beginPendingSaveWatch(offer)
    await vi.advanceTimersByTimeAsync(8500)
    expect(collect).toHaveBeenCalledTimes(1)
    expect(render).not.toHaveBeenCalled()
    expect(saveOfferState.watch.kind).toBe(SavePageWatchKind.Idle)
    expect(saveOfferState.dismissedOfferIds.has(offer.offerId)).toBe(true)
    expect(vi.getTimerCount()).toBe(0)
  },
)

async function unchangedSubmission(delay = 0) {
  const observations = fixture()
  if (submitted.kind !== 'SubmittedLogin')
    throw new Error('Expected submitted evidence')
  const present: LoginSaveCommitEvidence = {
    kind: 'SubmittedLogin',
    observation: {
      ...submitted.observation,
      observation: { ...observation, authFieldsPresent: true },
    },
  }
  observations.collect.mockResolvedValue(present)
  if (delay > 0) {
    observations.collect.mockImplementation(
      () =>
        new Promise((resolve) => {
          window.setTimeout(() => resolve(present), delay)
        }),
    )
    observations.eligibility.mockImplementation(
      () =>
        new Promise((resolve) => {
          window.setTimeout(() => resolve({ eligibility: 'Waiting' }), delay)
        }),
    )
  }
  document.body.innerHTML =
    '<form><input autocomplete="username" value="user"><input type="password" autocomplete="current-password" value="example"><button>Sign in</button></form><p>Feed</p>'
  const form = document.querySelector('form')
  const feed = document.querySelector('p')
  if (!form || !feed) throw new Error('Expected login page')
  vi.spyOn(
    authenticationRuntimeTransport,
    'sendLoginSaveOfferRuntimeMessage',
  ).mockResolvedValue({
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: { kind: 'offer-available', offer },
  })
  const event = new SubmitEvent('submit')
  const trust: PropertyDescriptor = { value: true }
  Object.defineProperty(event, 'isTrusted', trust)
  form.dispatchEvent(event)
  await loginSaveInteraction.captureSubmission(event)
  await vi.advanceTimersByTimeAsync(0)
  if (delay === 0) expect(observations.eligibility).toHaveBeenCalledTimes(1)
  return { ...observations, form, feed }
}

test('a visible submitted form waits through external mutations and duplicate scans with one fresh expiry check', async () => {
  const { collect, eligibility, feed } = await unchangedSubmission()
  for (let i = 0; i < 80; i++) {
    feed.textContent = String(i)
    await vi.advanceTimersByTimeAsync(75)
    await loginSaveInteraction.evaluatePendingSaveEvidence()
  }
  expect(collect).toHaveBeenCalledTimes(1)
  const state = saveOfferState.watch
  if (state.kind !== SavePageWatchKind.Watching)
    throw new Error('Expected a live watch')
  expect(state.watch.sensor.sawMutation).toBe(true)
  eligibility.mockResolvedValueOnce({ eligibility: 'Expired' })
  const dismiss = vi
    .spyOn(authenticationRuntimeTransport, 'sendLoginSaveActionRuntimeMessage')
    .mockResolvedValue({
      kind: RuntimeMessageDeliveryKind.Delivered,
      response: { kind: 'completed' },
    })
  await vi.advanceTimersByTimeAsync(1999)
  expect(collect).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(1)
  expect(collect).toHaveBeenCalledTimes(2)
  expect(dismiss).toHaveBeenCalledTimes(1)
  expect(vi.getTimerCount()).toBe(0)
})

test.each([
  'CSS',
  'error',
  'navigation',
  'detached and restored',
  'field attribute',
])('%s wakes the visible submitted form', async (change) => {
  const { form, collect } = await unchangedSubmission()
  switch (change) {
    case 'CSS': {
      const style = document.createElement('div').style
      style.display = 'none'
      const getStyle = window.getComputedStyle.bind(window)
      vi.spyOn(window, 'getComputedStyle').mockImplementation((node) =>
        node === form ? style : getStyle(node),
      )
      break
    }
    case 'error': {
      const error = document.createElement('div')
      error.setAttribute('role', 'alert')
      document.body.append(error)
      break
    }
    case 'navigation': {
      const state: Record<string, never> = {}
      history.replaceState(state, '', '/new')
      break
    }
    case 'detached and restored':
      form.remove()
      document.body.append(form)
      break
    case 'field attribute':
      form.querySelector('input')?.setAttribute('readonly', '')
      break
  }
  await vi.advanceTimersByTimeAsync(250)
  expect(collect.mock.calls.length).toBeGreaterThan(1)
})

test('a form restored by CSS during classification invalidates an eligible reply', async () => {
  const { form, collect, eligibility, render } = await unchangedSubmission()
  const hidden = document.createElement('div').style
  hidden.display = 'none'
  const getStyle = window.getComputedStyle.bind(window)
  const styles = vi
    .spyOn(window, 'getComputedStyle')
    .mockImplementation((node) => (node === form ? hidden : getStyle(node)))
  const pending = deferred<LoginSaveOutcomeDecision>()
  collect.mockResolvedValueOnce(submitted)
  eligibility.mockReturnValueOnce(pending.promise)
  await vi.advanceTimersByTimeAsync(250)
  expect(eligibility).toHaveBeenCalledTimes(2)
  styles.mockRestore()
  pending.resolve({ eligibility: 'Eligible' })
  await vi.advanceTimersByTimeAsync(250)
  expect(render).not.toHaveBeenCalled()
  expect(eligibility).toHaveBeenCalledTimes(3)
})

test('text edits invalidate evidence without adding a submission transition', async () => {
  const text = document.createTextNode('Before')
  document.body.append(text)
  const { eligibility, render } = fixture()
  const pending = deferred<LoginSaveOutcomeDecision>()
  eligibility.mockReturnValueOnce(pending.promise)
  loginSaveInteraction.beginPendingSaveWatch(offer)
  await vi.advanceTimersByTimeAsync(0)
  text.data = 'Changed'
  pending.resolve({ eligibility: 'Eligible' })
  await vi.advanceTimersByTimeAsync(0)
  expect(render).not.toHaveBeenCalled()
  expect(eligibility).toHaveBeenCalledTimes(2)
  const state = saveOfferState.watch
  if (state.kind !== SavePageWatchKind.Watching)
    throw new Error('Expected a live watch')
  expect(state.watch.sawMutation).toBe(false)
  expect(state.watch.sensor.sawMutation).toBe(false)
})

test('a slow Waiting decision can settle through unrelated updates without starving the watch', async () => {
  const { collect, eligibility, feed, render } = await unchangedSubmission(75)
  for (let i = 0; i < 100; i++) {
    feed.textContent = String(i)
    await vi.advanceTimersByTimeAsync(10)
  }
  expect(collect).toHaveBeenCalledTimes(1)
  expect(eligibility).toHaveBeenCalledTimes(1)
  expect(render).not.toHaveBeenCalled()
  expect(saveOfferState.watch.kind).toBe(SavePageWatchKind.Watching)
})

test('constant invalidation cannot spin or accept stale authorization while submitted fields are absent', async () => {
  const { collect, eligibility, render } = fixture()
  eligibility.mockImplementation(
    () =>
      new Promise((resolve) => {
        window.setTimeout(() => resolve({ eligibility: 'Eligible' }), 25)
      }),
  )
  loginSaveInteraction.beginPendingSaveWatch(offer)
  for (let i = 0; i < 100; i++) {
    await vi.advanceTimersByTimeAsync(10)
    document.body.textContent = String(i)
  }
  expect(render).not.toHaveBeenCalled()
  expect(collect.mock.calls.length).toBeLessThanOrEqual(9)
  await vi.advanceTimersByTimeAsync(300)
  expect(render).toHaveBeenCalledTimes(1)
})
