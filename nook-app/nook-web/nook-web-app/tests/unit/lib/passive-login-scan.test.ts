import { Effect } from 'effect'
import {
  focusedCredentialInteraction,
  FocusedSurfaceKind,
  FocusedUiDisposition,
} from '../../../../nook-web-extension/src/content/autofill/focused-credential-interaction'
import { afterEach, expect, test, vi } from 'vitest'
import { BROWSER_MESSAGE_KEYS } from '../../../../nook-web-extension/src/lib/browser-message-keys'
import {
  authenticationFactObserverOptions,
  AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS,
} from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
  type CompanionWasmSessionResponse,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  NookPageInputClassifier,
  AuthenticationWorkflowAction,
  classify_companion_authentication_workflow_facts,
  AuthenticationWorkflowSnapshotResponseKind,
  bind_authentication_page_observation_facts,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { handleCompanionWasmMessage } from '../../../../nook-web-extension/src/offscreen/session-companion-wasm-operations'
import { AutofillController } from '../../../../nook-web-extension/src/content/autofill'
import {
  authenticationRuntimeTransport,
  RuntimeMessageDeliveryKind,
} from '../../../../nook-web-extension/src/content/autofill/runtime-message-adapter'
import {
  widgetState,
  autofillActivity,
  WidgetWorkflowRootKind,
} from '../../../../nook-web-extension/src/content/autofill/state'
import { loginSaveInteraction } from '../../../../nook-web-extension/src/content/autofill/login-save'
import { authenticationWidgetRenderer } from '../../../../nook-web-extension/src/content/autofill/widget-rendering'
import { workflowUi } from '../../../../nook-web-extension/src/content/autofill/workflow-ui'
import {
  PilotVaultConnectionKind,
  type PilotVaultConnection,
} from '../../../../nook-web-extension/src/content/autofill/widget-presentation-state'

import { passwordFieldDiscovery } from '../../../../nook-web-shared/src/extension/password-forms'
import {
  AuthenticationObservationBindingKind,
  RevalidatedAuthenticationAction,
  RevalidatedAuthenticationActionOutcomeKind,
  RevalidatedAuthenticationActResultKind,
} from '../../../../nook-web-extension/src/content/autofill/workflow-revalidation'

vi.hoisted(() => {
  vi.stubGlobal('chrome', {
    runtime: { id: 'fixture', onMessage: { addListener: () => {} } },
  })
  vi.stubGlobal('__NOOK_EXTENSION_DIAGNOSTICS_ENABLED__', false)
})
vi.mock(
  '../../../../nook-web-extension/src/content/autofill/companion-wasm-gate',
)

type Reply = { ok: true; result: CompanionWasmSessionResponse } | { ok: false }
class ScanRuntime {
  readonly id = 'fixture'
  readonly requests: CompanionWasmRuntimeMessage[] = []
  sendMessage(
    message: CompanionWasmRuntimeMessage,
    reply: (result: Reply) => void,
  ): void {
    this.requests.push(message)
    void handleCompanionWasmMessage(message).then((result) =>
      result.match(
        (value) => reply({ ok: true, result: value }),
        () => reply({ ok: false }),
      ),
    )
  }
  get classifications() {
    return this.requests.filter(
      (message) =>
        message.type === CompanionWasmSessionMessageType.ClassifyPageInputs,
    )
  }
}

type Snapshot =
  typeof authenticationRuntimeTransport.sendAuthenticationWorkflowSnapshotRuntimeMessage
async function snapshot(
  message: Parameters<Snapshot>[0],
): ReturnType<Snapshot> {
  const verdict = classify_companion_authentication_workflow_facts(
    message.payload,
  )
  if (verdict.kind !== 'matched')
    return { kind: RuntimeMessageDeliveryKind.Unavailable }
  const facts = message.payload.observations[verdict.snapshot.observationIndex]
  if (!facts) throw new Error('Missing login observation')
  const batch: Parameters<
    typeof bind_authentication_page_observation_facts
  >[0] = { observations: [facts] }
  return {
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: {
      verdict: {
        kind: AuthenticationWorkflowSnapshotResponseKind.Matched,
        snapshot: verdict.snapshot,
      },
      loginMatches: {
        kind: 'ready',
        count: 1,
        description: BROWSER_MESSAGE_KEYS.WidgetLoginSingleDescription,
      },
      selectedFacts: { state: 'selected', facts },
      pilotCapability: 'propose-action',
      savedLoginCapability: 'fill-saved-login',
      factsBindingToken: bind_authentication_page_observation_facts(batch),
      savedLoginActionAvailable: true,
    },
  }
}

type LoginFixtureOptions = {
  malformedFirstScan?: boolean
  hiddenField?: HTMLInputElement
  initialConnection?: PilotVaultConnection
}

async function loginPage(options?: LoginFixtureOptions) {
  vi.useFakeTimers()
  vi.stubGlobal('__NOOK_EXTENSION_DIAGNOSTICS_ENABLED__', false)
  const runtime = new ScanRuntime()
  vi.stubGlobal('chrome', { runtime })
  const request: ConstructorParameters<typeof AutofillController>[0] = {
    autofillActivity,
  }
  const lifecycle = new AutofillController(request)
  document.body.innerHTML =
    '<form id="login" method="post" action="/login"><input autocomplete="username" name="username"><input autocomplete="current-password" name="password" type="password"><button type="submit">Sign in</button></form>'
  if (options?.hiddenField) document.forms[0]?.prepend(options.hiddenField)
  const counter = document.createElement('button')
  counter.type = 'button'
  const text = document.createTextNode('Feed 0')
  counter.append(text)
  const label = document.createElement('span')
  label.id = 'tool'
  label.textContent = 'Browse'
  const tool = document.createElement('button')
  tool.type = 'button'
  tool.setAttribute('aria-labelledby', 'tool')
  const feed = document.createElement('section')
  feed.append(counter)
  document.body.append(feed, label, tool)
  const host = document.createElement('aside')
  host.id = 'nook-auth-widget'
  const lookup = vi
    .spyOn(
      authenticationRuntimeTransport,
      'sendAuthenticationWorkflowSnapshotRuntimeMessage',
    )
    .mockImplementation(snapshot)
  loginSaveInteraction.resetPendingSaveLookup()
  const pending = vi
    .spyOn(authenticationRuntimeTransport, 'sendLoginSavePendingRuntimeMessage')
    .mockResolvedValue({
      kind: RuntimeMessageDeliveryKind.Delivered,
      response: { ok: true, state: 'unavailable' },
    })
  vi.spyOn(widgetState.googleLoginContinuation, 'observe').mockResolvedValue()
  const connection = vi
    .spyOn(workflowUi, 'loadPilotVaultConnection')
    .mockResolvedValue({ kind: PilotVaultConnectionKind.Connected })
  if (options?.initialConnection)
    connection.mockResolvedValueOnce(options.initialConnection)
  vi.spyOn(authenticationWidgetRenderer, 'renderWidget').mockImplementation(
    async ({ workflow, facts }) => {
      const root: Parameters<typeof widgetState.setRenderedWorkflowRoot>[0] = {
        kind: WidgetWorkflowRootKind.Assigned,
        observation: workflow,
        facts,
      }
      if (!host.isConnected) {
        document.body.append(host)
        widgetState.attachHost(host)
      }
      widgetState.assignWorkflowKey('login')
      widgetState.setRenderedWorkflowRoot(root)
    },
  )
  if (options?.malformedFirstScan) {
    vi.spyOn(runtime, 'sendMessage').mockImplementationOnce(
      (message, reply) => {
        if (message.type !== CompanionWasmSessionMessageType.ClassifyPageInputs)
          throw new Error('Expected classification')
        const result = NookPageInputClassifier.classify_page_inputs(
          message.payload,
        )
        Reflect.set(result, 'usernameEvidenceByStrength', 'invalid')
        const incomplete: Reply = { ok: true, result }
        reply(incomplete)
      },
    )
    await lifecycle.documentReady()
    expect(lookup).not.toHaveBeenCalled()
    expect(host.isConnected).toBe(false)
  }
  await lifecycle.documentReady()
  expect(runtime.classifications).toHaveLength(1)
  expect(lookup).toHaveBeenCalledOnce()
  expect(connection).toHaveBeenCalledOnce()
  expect(host.isConnected).toBe(true)
  const observer = new MutationObserver(() => {})
  observers.push(observer)
  const observerOptions: MutationObserverInit = {
    ...authenticationFactObserverOptions,
    attributeFilter: [...authenticationFactObserverOptions.attributeFilter],
  }
  observer.observe(document.body, observerOptions)
  const mutate = () => {
    const records = observer.takeRecords()
    expect(records.length).toBeGreaterThan(0)
    lifecycle.handleMutations(records)
  }
  const flush = () =>
    vi.advanceTimersByTimeAsync(AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS + 5)
  return {
    runtime,
    lookup,
    connection,
    pending,
    host,
    counter,
    text,
    label,
    tool,
    lifecycle,
    mutate,
    flush,
  }
}

const observers: MutationObserver[] = []
afterEach(() => {
  for (const observer of observers.splice(0)) observer.disconnect()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
  widgetState.clearRenderedWidget()
  autofillActivity.invalidate()
  document.body.replaceChildren()
})

// Exercise the cold module before the first valid evidence ranking arrives.
test('a malformed first classification fails closed and recovers on the next scan', async () => {
  const options: LoginFixtureOptions = { malformedFirstScan: true }
  const page = await loginPage(options)
  expect(page.lookup).toHaveBeenCalledOnce()
})

test('a stylesheet change revealed by a passive counter scan forces full discovery', async () => {
  const style = document.createElement('style')
  document.head.append(style)
  try {
    const page = await loginPage()
    const password = document.querySelector('input[type="password"]')
    if (!password) throw new Error('Missing password field')
    style.textContent = 'form input[type="password"] { display:none }'
    page.text.data = 'Feed 1'
    expect(getComputedStyle(password).display).toBe('none')
    page.runtime.requests.length = 0
    page.mutate()
    await page.flush()
    expect(page.runtime.requests.map((request) => request.type)).toContain(
      CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies,
    )
  } finally {
    style.remove()
  }
})

test('equivalent replacement inputs still require a new login decision', async () => {
  const page = await loginPage()
  const password = document.querySelector('input[type="password"]')
  if (!password) throw new Error('Missing password field')
  password.replaceWith(password.cloneNode())
  page.mutate()
  expect(page.host.isConnected).toBe(false)
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(2)
})

test('an unrelated counter keeps the live login without repeating workflow or vault queries', async () => {
  const page = await loginPage()
  page.runtime.requests.length = 0
  for (let index = 1; index <= 3; index++) {
    page.text.data = 'Feed ' + index
    page.mutate()
    await page.flush()
  }
  expect(page.runtime.requests.map((message) => message.type)).toEqual(
    Array(3).fill(CompanionWasmSessionMessageType.ClassifyPageInputs),
  )
  expect(page.lookup).toHaveBeenCalledOnce()
  expect(page.connection).toHaveBeenCalledOnce()
  expect(page.pending).toHaveBeenCalledOnce()
  expect(page.host.isConnected).toBe(true)
})

test.each(['visible', 'replaced'])(
  'a static hidden CSRF input stays passive until it is %s',
  async (change) => {
    const csrf = document.createElement('input')
    csrf.type = 'hidden'
    csrf.name = 'csrf_token'
    csrf.value = 'synthetic-csrf-value'
    const options: LoginFixtureOptions = { hiddenField: csrf }
    const page = await loginPage(options)
    expect(csrf.isConnected).toBe(true)
    const initial = page.runtime.requests.length
    page.text.data = 'Feed 1'
    page.mutate()
    await page.flush()
    expect(
      page.runtime.requests.slice(initial).map((message) => message.type),
    ).toEqual([CompanionWasmSessionMessageType.ClassifyPageInputs])
    expect(page.lookup).toHaveBeenCalledOnce()
    expect(JSON.stringify(page.runtime.requests)).not.toContain(csrf.value)
    expect(JSON.stringify(page.lookup.mock.calls)).not.toContain(csrf.value)
    if (change === 'visible') csrf.type = 'text'
    else csrf.replaceWith(csrf.cloneNode())
    page.mutate()
    await page.flush()
    expect(page.runtime.classifications).toHaveLength(3)
    expect(page.lookup).toHaveBeenCalledTimes(2)
  },
)

test.each(['before', 'after'])(
  'an explicit refresh %s a passive mutation always rechecks authorization',
  async (order) => {
    const page = await loginPage()
    if (order === 'before') page.lifecycle.requestSurface()
    page.text.data = 'Feed 1'
    page.mutate()
    if (order === 'after') page.lifecycle.requestSurface()
    await page.flush()
    expect(page.lookup).toHaveBeenCalledTimes(2)
    expect(page.connection).toHaveBeenCalledTimes(2)
  },
)

test.each(['text', 'replacement', 'label'])(
  'discovers an external passkey button changed through %s',
  async (source) => {
    const page = await loginPage()
    if (source === 'text') page.text.data = 'Use passkey'
    if (source === 'replacement') page.counter.textContent = 'Use passkey'
    if (source === 'label') page.label.textContent = 'Use passkey'
    page.mutate()
    await page.flush()
    expect(page.runtime.classifications).toHaveLength(2)
    expect(
      passwordFieldDiscovery
        .findPasskeyControls()
        .map((candidate) => candidate.control),
    ).toContain(source === 'label' ? page.tool : page.counter)
    expect(page.lookup).toHaveBeenCalledTimes(2)
  },
)

test('a previously unrelated external control can become a login submitter', async () => {
  const page = await loginPage()
  page.counter.type = 'submit'
  page.counter.setAttribute('form', 'login')
  page.text.data = 'Continue'
  page.mutate()
  await page.flush()
  expect(page.runtime.classifications).toHaveLength(2)
  expect(page.lookup).toHaveBeenCalledTimes(2)
})

test('a global verification heading gets a fresh workflow decision with the checkpoint', async () => {
  const page = await loginPage()
  const heading = document.createElement('h2')
  heading.textContent = 'Verify your email to continue'
  document.body.append(heading)
  page.mutate()
  await page.flush()
  expect(page.runtime.classifications).toHaveLength(2)
  expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
  expect(
    page.lookup.mock.calls.at(-1)?.[0].payload.observations[0]?.ceremony
      .manualCheckpoint,
  ).toBe('present')
})

test('changing CSS visibility does not leave an old login action mounted', async () => {
  const page = await loginPage()
  const form = document.querySelector('form')
  if (!form) throw new Error('Missing login form')
  form.style.display = 'none'
  page.mutate()
  expect(page.host.isConnected).toBe(false)
  await page.flush()
  expect(page.runtime.classifications).toHaveLength(2)
})

test('a passive scan never authorizes a later fill when the fresh request is refused', async () => {
  const page = await loginPage()
  page.text.data = 'Feed 1'
  page.mutate()
  await page.flush()
  const rendered = widgetState.renderedWorkflowRoot
  if (rendered.kind !== WidgetWorkflowRootKind.Assigned)
    throw new Error('Expected a mounted workflow')
  page.lookup.mockClear()
  page.lookup.mockResolvedValueOnce({
    kind: RuntimeMessageDeliveryKind.Unavailable,
  })
  const act = vi.fn(() => ({
    kind: RevalidatedAuthenticationActResultKind.Acted,
  }))
  const request: ConstructorParameters<
    typeof RevalidatedAuthenticationAction
  >[0] = {
    workflow: rendered.observation,
    expectedAction: AuthenticationWorkflowAction.ContinueWithNook,
    observationBinding: { kind: AuthenticationObservationBindingKind.Unbound },
    approvalIsActive: () => true,
    act,
  }
  expect(
    (await new RevalidatedAuthenticationAction(request).execute()).kind,
  ).toBe(RevalidatedAuthenticationActionOutcomeKind.Rejected)
  expect(page.lookup).toHaveBeenCalledOnce()
  expect(act).not.toHaveBeenCalled()
})

test('an unavailable page classification cannot keep a stale login decision', async () => {
  const page = await loginPage()
  const classify = vi
    .spyOn(page.runtime, 'sendMessage')
    .mockImplementationOnce((message, reply) => {
      expect(message.type).toBe(
        CompanionWasmSessionMessageType.ClassifyPageInputs,
      )
      const failed: Reply = { ok: false }
      reply(failed)
    })
  page.text.data = 'Feed 1'
  page.mutate()
  await page.flush()
  expect(classify).toHaveBeenCalled()
  expect(page.lookup).toHaveBeenCalledTimes(2)
})

test('a delayed passive classification cannot replace a newer passkey decision', async () => {
  const page = await loginPage()
  const deliver = page.runtime.sendMessage.bind(page.runtime)
  const held = vi
    .spyOn(page.runtime, 'sendMessage')
    .mockImplementationOnce(() => {})
  page.text.data = 'Feed 1'
  page.mutate()
  await page.flush()
  const first = held.mock.calls[0]
  if (
    !first ||
    first[0].type !== CompanionWasmSessionMessageType.ClassifyPageInputs
  )
    throw new Error('Expected a pending field classification')
  page.text.data = 'Use passkey'
  page.mutate()
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(2)
  deliver(...first)
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(2)
  expect(
    passwordFieldDiscovery
      .findPasskeyControls()
      .map((candidate) => candidate.control),
  ).toContain(page.counter)
})

test.each(['missing field evidence', 'missing rank', 'non-array ranks'])(
  'an incomplete classifier response (%s) cannot retain the prior login decision',
  async (problem) => {
    const page = await loginPage()
    vi.spyOn(page.runtime, 'sendMessage').mockImplementationOnce(
      (message, reply) => {
        if (message.type !== CompanionWasmSessionMessageType.ClassifyPageInputs)
          throw new Error('Expected field classification')
        const result = NookPageInputClassifier.classify_page_inputs(
          message.payload,
        )
        const password = result.fields[1]
        if (!password) throw new Error('Expected the password field')
        if (problem === 'missing field evidence')
          Reflect.deleteProperty(password, 'authenticationUsernameEvidence')
        if (problem === 'missing rank') result.usernameEvidenceByStrength.pop()
        if (problem === 'non-array ranks')
          Reflect.set(result, 'usernameEvidenceByStrength', 'invalid')
        const incomplete: Reply = { ok: true, result }
        reply(incomplete)
      },
    )
    page.text.data = 'Feed 1'
    page.mutate()
    await page.flush()
    expect(page.lookup).toHaveBeenCalledTimes(2)
  },
)

test('a previously unavailable vault connection is checked again on the next mutation', async () => {
  const options: LoginFixtureOptions = {
    initialConnection: { kind: PilotVaultConnectionKind.Unavailable },
  }
  const page = await loginPage(options)
  page.connection.mockResolvedValueOnce({
    kind: PilotVaultConnectionKind.NotConnected,
  })
  page.text.data = 'Feed 1'
  page.mutate()
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(2)
  expect(page.connection).toHaveBeenCalledTimes(2)
})

test.each(['passwordDisclosureControls', 'implicitSubmissions'] as const)(
  'a partial %s policy response cannot authorize passive reuse',
  async (key) => {
    const page = await loginPage()
    const send = page.runtime.sendMessage.bind(page.runtime)
    let truncated = false
    vi.spyOn(page.runtime, 'sendMessage').mockImplementation((message, reply) =>
      send(message, (value) => {
        if (
          !truncated &&
          message.type ===
            CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies &&
          value.ok &&
          value.result &&
          typeof value.result === 'object' &&
          'implicitSubmissions' in value.result &&
          value.result[key].length > 0
        ) {
          truncated = true
          const partial: Reply = {
            ok: true,
            result: { ...value.result, [key]: [] },
          }
          reply(partial)
          return
        }
        reply(value)
      }),
    )
    await page.lifecycle.documentReady()
    expect(truncated).toBe(true)
    page.runtime.requests.length = 0
    page.text.data = 'Feed 1'
    page.mutate()
    await page.flush()
    expect(page.runtime.requests.map((request) => request.type)).toContain(
      CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies,
    )
  },
)

test('a rejected workflow is retried even with a mounted focused fallback', async () => {
  const page = await loginPage()
  page.lookup.mockResolvedValueOnce({
    kind: RuntimeMessageDeliveryKind.Delivered,
    response: {
      verdict: {
        kind: AuthenticationWorkflowSnapshotResponseKind.Rejected,
        reason: 'extension-session-response-missing',
      },
      loginMatches: { kind: 'unavailable' },
      selectedFacts: { state: 'notApplicable' },
      pilotCapability: 'hidden',
      savedLoginCapability: 'unavailable',
      factsBindingToken: false,
      savedLoginActionAvailable: false,
    },
  })
  vi.spyOn(focusedCredentialInteraction, 'hasSurface', 'get').mockReturnValue(
    FocusedSurfaceKind.Visible,
  )
  vi.spyOn(
    focusedCredentialInteraction,
    'canRetainPassiveSurface',
  ).mockReturnValue(true)
  const fallback = vi
    .spyOn(focusedCredentialInteraction, 'tryRender')
    .mockImplementation(async () => {
      const root: Parameters<typeof widgetState.setRenderedWorkflowRoot>[0] = {
        kind: WidgetWorkflowRootKind.Unassigned,
      }
      widgetState.setRenderedWorkflowRoot(root)
      return FocusedUiDisposition.Ready
    })
  await page.lifecycle.documentReady()
  expect(fallback).toHaveBeenCalledOnce()
  expect(page.host.isConnected).toBe(true)
  expect(widgetState.renderedWorkflowRoot.kind).toBe(
    WidgetWorkflowRootKind.Unassigned,
  )
  page.text.data = 'Feed 1'
  page.mutate()
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(3)
  expect(page.connection).toHaveBeenCalledTimes(2)
  expect(widgetState.renderedWorkflowRoot.kind).toBe(
    WidgetWorkflowRootKind.Assigned,
  )
})

test('an empty document checks for a pending save without starting a credential, enrollment or focus workflow', () =>
  Effect.runPromise(
    Effect.gen(function* () {
      vi.useFakeTimers()
      document.body.innerHTML = '<article>Read me</article>'
      const runtime = new ScanRuntime()
      vi.stubGlobal('chrome', { runtime })
      loginSaveInteraction.resetPendingSaveLookup()
      const pending = vi
        .spyOn(
          authenticationRuntimeTransport,
          'sendLoginSavePendingRuntimeMessage',
        )
        .mockResolvedValue({
          kind: RuntimeMessageDeliveryKind.Delivered,
          response: { ok: true, state: 'unavailable' },
        })
      const focus = vi.spyOn(focusedCredentialInteraction, 'tryRender')
      const request: ConstructorParameters<typeof AutofillController>[0] = {
        autofillActivity,
      }
      const controller = new AutofillController(request)
      yield* Effect.promise(() => controller.documentReady())
      expect(pending).toHaveBeenCalledOnce()
      expect(runtime.requests).toEqual([])
      expect(focus).not.toHaveBeenCalled()
      const initial = autofillActivity.sequence
      // Ordinary cards can include buttons without turning route changes into new logins.
      document.body.insertAdjacentHTML(
        'beforeend',
        '<article><h2>Video</h2><button>Play</button></article>',
      )
      controller.routeChanged()
      controller.routeChanged()
      yield* Effect.promise(() =>
        vi.advanceTimersByTimeAsync(AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS + 5),
      )
      expect(autofillActivity.sequence).toBe(initial)
      expect(runtime.requests).toEqual([])
      expect(pending).toHaveBeenCalledOnce()
      loginSaveInteraction.resetPendingSaveLookup()
      controller.requestSave()
      controller.requestSave()
      yield* Effect.promise(() =>
        vi.advanceTimersByTimeAsync(AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS + 5),
      )
      expect(pending).toHaveBeenCalledTimes(2)
      expect(runtime.requests).toEqual([])
      expect(focus).not.toHaveBeenCalled()
    }),
  ))

test('a real login route change beats a passive update and refreshes once', async () => {
  const page = await loginPage()
  page.text.data = 'Feed 1'
  page.mutate()
  page.lifecycle.routeChanged()
  page.lifecycle.routeChanged()
  await page.flush()
  expect(page.lookup).toHaveBeenCalledTimes(2)
  expect(page.runtime.classifications).toHaveLength(2)
})

test('standalone recovery uses fresh checkpoints and ignores an enrollment reply after withdrawal', () =>
  Effect.runPromise(
    Effect.gen(function* () {
      document.body.innerHTML =
        '<h1>Save your recovery codes</h1><div data-nook-manual-checkpoint></div>'
      const runtime = new ScanRuntime()
      vi.stubGlobal('chrome', { runtime })
      const host = document.createElement('aside')
      const match = vi
        .spyOn(
          authenticationRuntimeTransport,
          'sendCompanionWasmRuntimeMessage',
        )
        .mockImplementation((message) =>
          Effect.runPromise(
            Effect.sync(() => {
              expect(message.type).toBe(
                CompanionWasmSessionMessageType.AuthenticationEnrollmentWorkflowMatch,
              )
              expect(message.payload).toMatchObject({
                manualCheckpointPresent: true,
              })
              autofillActivity.invalidate()
              document.body.append(host)
              widgetState.attachHost(host)
              const refused: Awaited<
                ReturnType<
                  typeof authenticationRuntimeTransport.sendCompanionWasmRuntimeMessage
                >
              > = {
                kind: RuntimeMessageDeliveryKind.Unavailable,
              }
              return refused
            }),
          ),
        )
      const request: ConstructorParameters<typeof AutofillController>[0] = {
        autofillActivity,
      }
      const controller = new AutofillController(request)
      yield* Effect.promise(() => controller.documentReady())
      expect(match).toHaveBeenCalledOnce()
      expect(runtime.classifications).toHaveLength(1)
      expect(runtime.requests.map((request) => request.type)).not.toContain(
        CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies,
      )
      expect(host.isConnected).toBe(true)
    }),
  ))
