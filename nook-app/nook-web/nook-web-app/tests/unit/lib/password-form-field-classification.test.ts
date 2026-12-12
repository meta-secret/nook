import { Effect } from 'effect'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { PasswordFormWorkflowObservation } from '../../../../nook-web-shared/src/extension/password-form-workflow-observation'
import {
  AuthenticationWorkflowActivity,
  NookPageInputClassifier,
} from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import {
  CompanionWasmLabelKind,
  CompanionWasmSessionMessageType,
  type CompanionWasmRuntimeMessage,
  type CompanionWasmSessionResponse,
} from '../../../../nook-web-shared/src/extension/companion-wasm-runtime-messages'
import {
  PasswordFormScopeKind,
  passwordFieldDiscovery,
} from '../../../../nook-web-shared/src/extension/password-form-fields'
import { handleCompanionWasmMessage } from '../../../../nook-web-extension/src/offscreen/session-companion-wasm-operations'

type ClassificationReply =
  { ok: true; result: CompanionWasmSessionResponse } | { ok: false }

/** A content script's Chrome transport, connected to the real offscreen handler. */
class PageInputRuntime {
  readonly id = 'page-input-classification-test'
  readonly requests: CompanionWasmRuntimeMessage[] = []

  get policies() {
    return this.requests
      .filter(
        (message) =>
          message.type ===
          CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies,
      )
      .map((message) => message.payload)
  }

  sendMessage(
    message: CompanionWasmRuntimeMessage,
    callback: (reply: ClassificationReply) => void,
  ): void {
    this.requests.push(message)
    void handleCompanionWasmMessage(message).then((result) => {
      result.match(
        (value) => callback({ ok: true, result: value }),
        () => callback({ ok: false }),
      )
    })
  }
}

/** The first form's advance control is associated by form ID, outside its subtree. */
function renderForms(): HTMLFormElement {
  document.body.innerHTML = `
    <form id="first">
      <input id="address" type="email" autocomplete="email" value="entered-fixture-value">
      <input id="ignored" disabled autocomplete="username">
    </form>
    <button form="first" type="submit">Continue</button>
    <form id="second">
      <input id="account" autocomplete="username">
      <input id="challenge" inputmode="numeric" autocomplete="one-time-code">
    </form>
  `
  const form = document.querySelector('#first')
  if (!(form instanceof HTMLFormElement)) throw new Error('expected first form')
  return form
}

function discoveredFields(owner: HTMLFormElement) {
  const root = document
  const scoped = {
    root,
    formScope: { kind: PasswordFormScopeKind.Owned, owner },
  } as const
  return {
    usernames: passwordFieldDiscovery
      .findUsernameFields({ root })
      .map((field) => field.id),
    codes: passwordFieldDiscovery
      .findOneTimeCodeFields({ root })
      .map((field) => field.id),
    scopedEvidence: passwordFieldDiscovery.usernameEvidence(scoped),
    pageEvidence: passwordFieldDiscovery.usernameEvidence({ root }),
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  document.body.replaceChildren()
})

function holdClassification(runtime: PageInputRuntime) {
  const send = vi.spyOn(runtime, 'sendMessage').mockImplementationOnce(() => {})
  const applied =
    passwordFieldDiscovery.prepareCompanionClassification(document)
  const delivery = send.mock.calls.at(-1)
  if (
    !delivery ||
    delivery[0].type !== CompanionWasmSessionMessageType.ClassifyPageInputs
  )
    throw new Error('Expected a page classification request')
  const [message, reply] = delivery
  const result = NookPageInputClassifier.classify_page_inputs(message.payload)
  return {
    payload: message.payload,
    apply() {
      reply({ ok: true, result })
      return applied
    },
    incomplete() {
      reply({ ok: true, result: { ...result, labels: [] } })
      return applied
    },
    fail() {
      reply({ ok: false })
      return applied
    },
  }
}

describe('advance controls in a classification batch', () => {
  test('queries once per batch and refreshes external form ownership', async () => {
    const runtime = new PageInputRuntime()
    const browser = { runtime }
    vi.stubGlobal('chrome', browser)
    renderForms()
    const queries = vi.spyOn(document, 'querySelectorAll')
    const first = holdClassification(runtime)
    expect(
      first.payload.fields.map(
        (field) => field.loginContextObservation.advanceControlLabel,
      ),
    ).toEqual(['Continue', 'Continue', '', ''])
    await first.apply()
    expect(
      queries.mock.calls.filter(([selector]) =>
        selector.includes('#identifierNext'),
      ),
    ).toHaveLength(1)
    expect(
      queries.mock.calls.filter(([selector]) => selector === 'input'),
    ).toHaveLength(1)

    expect(queries.mock.calls.map(([selector]) => selector)).not.toContain(
      'input[type="checkbox"]',
    )
    document.querySelector('button')?.setAttribute('form', 'second')
    const next = holdClassification(runtime)
    expect(
      next.payload.fields.map(
        (field) => field.loginContextObservation.advanceControlLabel,
      ),
    ).toEqual(['', '', 'Continue', 'Continue'])
    await next.apply()
    expect(
      queries.mock.calls.filter(([selector]) =>
        selector.includes('#identifierNext'),
      ),
    ).toHaveLength(2)
  })

  test('subtree fields see external controls in document order while labels stay inside the root', async () => {
    const runtime = new PageInputRuntime()
    const browser = { runtime }
    vi.stubGlobal('chrome', browser)
    const form = renderForms()
    document.querySelector('button')?.replaceChildren('Cobalt')
    form.insertAdjacentHTML('beforeend', '<button>Quartz</button>')
    await passwordFieldDiscovery.prepareCompanionClassification(form)
    const message = runtime.requests.find(
      (request) =>
        request.type === CompanionWasmSessionMessageType.ClassifyPageInputs,
    )
    expect(
      message?.payload.fields.map(
        (field) => field.loginContextObservation.advanceControlLabel,
      ),
    ).toEqual(['Quartz Cobalt', 'Quartz Cobalt'])
    expect(
      message?.payload.labels
        .filter((label) => label.kind === CompanionWasmLabelKind.LoginAdvance)
        .map((label) => label.value),
    ).toEqual(['Quartz'])
  })
})

describe('document label classification', () => {
  test('negative page text does not accumulate across repeated updates', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const walk = vi.spyOn(document, 'createTreeWalker')
    const action = document.createElement('button')
    document.body.append(action)
    for (let index = 0; index < 30; index += 1) {
      action.textContent = 'Feed update ' + index
      await passwordFieldDiscovery.prepareCompanionClassification(document)
      expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(
        false,
      )
    }
    // Each live classification reads fresh text. Until Rust has recognized
    // any checkpoint body, looking up an exact positive cannot match.
    expect(walk).toHaveBeenCalledTimes(30)
    const marker = document.createElement('div')
    marker.setAttribute('data-nook-manual-checkpoint', '')
    document.body.append(marker)
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    marker.remove()
    // The direct host invokes Rust on a miss, which makes even negative
    // cache entries observable without exposing the cache to production.
    vi.stubGlobal('chrome', {})
    const classify = vi.spyOn(NookPageInputClassifier, 'classify_label')
    for (let index = 0; index < 30; index += 1) {
      action.textContent = 'Feed update ' + index
      expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(
        false,
      )
    }
    expect(classify).toHaveBeenCalledTimes(30)
  })

  test('a visible challenge still blocks when another explicit marker is hidden', () => {
    document.body.innerHTML =
      '<div hidden data-nook-manual-checkpoint></div><iframe title="CAPTCHA"></iframe>'
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    document.querySelector('iframe')?.remove()
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(false)
  })

  test('a restored checkpoint or passkey control is recognized before the next scan', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const copy = document.createElement('div')
    const checkbox = document.createElement('input')
    checkbox.type = 'checkbox'
    const button = document.createElement('button')
    document.body.append(copy, checkbox, button)
    copy.textContent = 'Verify your email to continue'
    await passwordFieldDiscovery.prepareCompanionClassification(document)

    copy.textContent = ''
    button.textContent = 'Use passkey'
    checkbox.setAttribute('aria-label', 'accept terms')
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    button.textContent = ''
    checkbox.removeAttribute('aria-label')
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(false)
    expect(passwordFieldDiscovery.findPasskeyControls()).toHaveLength(0)

    copy.textContent = 'Verify your email to continue'
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    copy.textContent = ''
    checkbox.setAttribute('aria-label', 'accept terms')
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    button.textContent = 'Use passkey'
    expect(passwordFieldDiscovery.findPasskeyControls()).toHaveLength(1)
  })

  test('late positive labels remain usable without reverting a newer field classification', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const field = document.createElement('input')
    field.autocomplete = 'username'
    const text = document.createTextNode('Check your email')
    document.body.append(field, text)
    const first = holdClassification(runtime)
    field.autocomplete = 'one-time-code'
    text.data = 'New content'
    const next = holdClassification(runtime)
    await next.apply()
    await first.apply()
    expect(
      passwordFieldDiscovery.findOneTimeCodeFields({ root: document }),
    ).toEqual([field])
    text.data = 'Check your email'
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
  })

  test('an incomplete reply leaves the previous login context and checkpoint usable', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    document.body.innerHTML =
      '<form><input autocomplete="username"><button>Cancel</button><button>Continue</button></form><p>Verify your email</p>'
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    const next = holdClassification(runtime)
    expect(
      next.payload.fields[0]?.loginContextObservation.advanceControlLabel,
    ).toBe('Continue')
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    await next.incomplete()
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
  })

  test('earlier success is available while a newer request is pending and after it fails', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    document.body.textContent = 'Please confirm your email'
    const first = holdClassification(runtime)
    document.body.textContent = 'Pending'
    const next = holdClassification(runtime)
    await first.apply()
    document.body.textContent = 'Please confirm your email'
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
    await next.fail()
    expect(passwordFieldDiscovery.pageHasManualCheckpoint(document)).toBe(true)
  })
})

describe('workflow policy requests', () => {
  const hints = {
    authenticatorSetupHint: 'absent',
    backupCodesHint: false,
  } as const

  test.each([1, 4])(
    'one pass bounds document work for %i owned forms',
    async (count) => {
      const forms = new PasswordFormWorkflowObservation(globalThis)
      document.body.innerHTML = Array.from(
        { length: count },
        (_, index) => `
        <form id="login-${index}" method="post" action="/login">
          <input autocomplete="username">
          <input type="password" autocomplete="current-password">
          <button>Sign in</button>
        </form>
        <input form="login-${index}" type="text" autocomplete="one-time-code">
      `,
      ).join('')
      const runtime = new PageInputRuntime()
      const browser = { runtime }
      vi.stubGlobal('chrome', browser)
      await passwordFieldDiscovery.prepareCompanionClassification(document)
      vi.unstubAllGlobals()
      const queries = vi.spyOn(document, 'querySelectorAll')
      const checkpoint = vi.spyOn(
        passwordFieldDiscovery,
        'pageHasManualCheckpoint',
      )
      const controls = vi.spyOn(passwordFieldDiscovery, 'findPasskeyControls')
      const observations = forms.summarizeAuthenticationWorkflowForms()
      expect(observations).toHaveLength(count)
      for (const observation of observations)
        expect(observation.summary.oneTimeCodeFieldCount).toBe(1)
      const selectors = queries.mock.calls.map(([selector]) => selector)
      // The DOM emulator searches stylesheets for each live input style read.
      // Bound those reads too, separately from Nook's fixed document budget.
      const styles = selectors.filter(
        (selector) => selector === 'style,link[rel="stylesheet"]',
      )
      expect(styles.length).toBeLessThanOrEqual(3 * count)
      expect(selectors.length).toBeLessThanOrEqual(6 + 3 * count)
      expect(selectors.length - styles.length).toBeLessThanOrEqual(6)
      expect(selectors).not.toContain('input[form]')
      expect(checkpoint).toHaveBeenCalledOnce()
      expect(
        controls.mock.calls.filter(([root]) => root === document),
      ).toHaveLength(1)
    },
  )

  test('a failed synchronous pass cannot retain an old form, passkey or checkpoint', () => {
    const forms = new PasswordFormWorkflowObservation(globalThis)
    document.body.innerHTML =
      '<form id="old"><input type="password"><button data-nook-passkey-control>Use passkey</button></form>'
    const failure = vi
      .spyOn(forms, 'authenticationPageObservationFacts')
      .mockImplementationOnce(() => {
        throw new Error('Interrupted observation')
      })
    expect(() => forms.summarizeAuthenticationWorkflowForms()).toThrow(
      'Interrupted observation',
    )
    failure.mockRestore()
    document.body.innerHTML =
      '<form id="fresh"><input type="password"></form><div data-nook-manual-checkpoint></div>'
    const [fresh] = forms.summarizeAuthenticationWorkflowForms()
    expect(fresh?.summary.manualCheckpointPresent).toBe(true)
    expect(fresh?.summary.passkeyControlPresent).toBe(false)
    expect(fresh?.summary.passwordFieldCount).toBe(1)
  })

  test('only the first empty scan requests progress and each warm scan still checks the live DOM', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    const summarize = vi.spyOn(forms, 'summarizeAuthenticationWorkflowForms')
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(1)
    expect(summarize).toHaveBeenCalledTimes(2)
    runtime.requests.length = 0
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(0)
    expect(summarize).toHaveBeenCalledTimes(3)
    expect(
      forms.authenticationActivityProgress(
        AuthenticationWorkflowActivity.ReadyLogin,
      ),
    ).toBeTruthy()
  })

  test('incomplete progress is retried before a warm scan can skip the request', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    const send = runtime.sendMessage.bind(runtime)
    vi.spyOn(runtime, 'sendMessage').mockImplementationOnce(
      (message, reply) => {
        send(message, (response) => {
          if (
            !response.ok ||
            !response.result ||
            typeof response.result !== 'object' ||
            !('pageFactsPriorities' in response.result)
          )
            throw new Error('Expected policy response')
          reply({
            ok: true,
            result: {
              ...response.result,
              activityProgress: response.result.activityProgress.slice(0, 4),
            },
          })
        })
      },
    )
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(
      forms.authenticationActivityProgress(
        AuthenticationWorkflowActivity.SaveOffer,
      ),
    ).toBe(false)
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(2)
    expect(
      forms.authenticationActivityProgress(
        AuthenticationWorkflowActivity.SaveOffer,
      ),
    ).toBeTruthy()
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(2)
  })

  test('an older login reply cannot repopulate decisions after a warm empty scan', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    await forms.prepareCompanionWorkflowPolicies(hints)
    document.body.innerHTML =
      '<form method="post" action="/login"><input autocomplete="username"><input type="password"><button>Sign in</button></form>'
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    runtime.requests.length = 0
    const send = runtime.sendMessage.bind(runtime)
    let release: () => void = () => {
      throw new Error('Expected an active login request')
    }
    vi.spyOn(runtime, 'sendMessage').mockImplementationOnce(
      (message, reply) => {
        release = () => send(message, reply)
      },
    )
    const active = forms.prepareCompanionWorkflowPolicies(hints)
    document.body.replaceChildren()
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(0)
    release()
    await active
    const facts = runtime.policies[0]?.pageFacts[0]
    if (!facts) throw new Error('Expected login facts')
    expect(forms.authenticationPageObservationFactsIsAdmissible(facts)).toBe(
      false,
    )
  })

  test('a late passkey control still receives native policy evaluation on a warm page', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    await forms.prepareCompanionWorkflowPolicies(hints)
    runtime.requests.length = 0
    document.body.innerHTML =
      '<form method="post" action="/login"><button type="button">Use passkey</button></form>'
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies[0]?.passkeyCandidates.length).toBeGreaterThan(0)
    expect(runtime.policies[1]?.pageFacts.length).toBeGreaterThan(0)
  })

  test.each([1, 4])(
    'one policy batch covers %i settled logins, with a fresh live projection before admission',
    (count) =>
      Effect.runPromise(
        Effect.gen(function* () {
          const runtime = new PageInputRuntime()
          vi.stubGlobal('chrome', { runtime })
          const forms = new PasswordFormWorkflowObservation(globalThis)
          document.body.innerHTML = Array.from(
            { length: count },
            (_, index) =>
              `<form id="form-${index}" action="/login/${index}" method="post"><input autocomplete="username"><input autocomplete="current-password" type="password"></form><button form="form-${index}">Log in</button>`,
          ).join('')
          yield* Effect.promise(() =>
            passwordFieldDiscovery.prepareCompanionClassification(document),
          )
          const summarize = vi.spyOn(
            forms,
            'summarizeAuthenticationWorkflowForms',
          )
          yield* Effect.promise(() =>
            forms.prepareCompanionWorkflowPolicies(hints),
          )
          expect(summarize).toHaveBeenCalledTimes(2)
          expect(runtime.policies).toHaveLength(1)
          const [policy] = runtime.policies
          expect(policy?.pageFacts).toHaveLength(count)
          if (!policy) throw new Error('Expected policy batch')
          expect(policy.implicitSubmissions).toEqual(
            policy.pageFacts.map(({ fields, ceremony }) => ({
              fields,
              ceremony,
              controlLabel: '',
              controlMachineIdentity: '',
            })),
          )
          for (const facts of policy.pageFacts) {
            expect(
              forms.authenticationPageObservationFactsIsAdmissible(facts),
            ).toBe(true)
          }
          expect(forms.summarizeAuthenticationWorkflowForms()).toHaveLength(
            count,
          )
        }),
      ),
  )

  test.each(['superseded', 'withdrawn'])(
    'a %s login preparation cannot authorize even identical current facts',
    (reason) =>
      Effect.runPromise(
        Effect.gen(function* () {
          const runtime = new PageInputRuntime()
          vi.stubGlobal('chrome', { runtime })
          const forms = new PasswordFormWorkflowObservation(globalThis)
          document.body.innerHTML =
            '<form action="/login" method="post"><input autocomplete="username"><input type="password" autocomplete="current-password"></form>'
          yield* Effect.promise(() =>
            passwordFieldDiscovery.prepareCompanionClassification(document),
          )
          const deliver = runtime.sendMessage.bind(runtime)
          const blocked = vi
            .spyOn(runtime, 'sendMessage')
            .mockImplementationOnce(() => {})
          let active = true
          const request = { ...hints, isCurrent: () => active }
          const pending = forms.prepareCompanionWorkflowPolicies(request)
          const held = blocked.mock.calls[0]
          if (
            !held ||
            held[0].type !==
              CompanionWasmSessionMessageType.EvaluateAuthenticationPolicies
          )
            throw new Error('Expected held policy')
          const facts = held[0].payload.pageFacts[0]
          if (!facts) throw new Error('Expected held facts')
          switch (reason) {
            case 'superseded':
              blocked.mockImplementationOnce((_message, reply) =>
                reply({ ok: false }),
              )
              yield* Effect.promise(() =>
                forms.prepareCompanionWorkflowPolicies(hints),
              )
              break
            case 'withdrawn':
              active = false
              break
          }
          deliver(...held)
          yield* Effect.promise(() => pending)
          expect(forms.completedWorkflowPreparation).toBe(0)
          expect(
            forms.authenticationPageObservationFactsIsAdmissible(facts),
          ).toBe(false)
          expect(forms.authenticationImplicitSubmitActuationIsSafe(facts)).toBe(
            false,
          )
          yield* Effect.promise(() =>
            forms.prepareCompanionWorkflowPolicies(hints),
          )
          expect(
            forms.authenticationPageObservationFactsIsAdmissible(facts),
          ).toBe(true)
          expect(forms.authenticationImplicitSubmitActuationIsSafe(facts)).toBe(
            true,
          )
        }),
      ),
  )

  test.each([
    'missing priority',
    'missing implicit',
    'denied',
    'changed action',
  ])('settled facts get a fresh Rust decision for %s', async (reason) => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    document.body.innerHTML =
      '<form method="post" action="/login"><input autocomplete="username"><input type="password"><button>Sign in</button></form>'
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    const send = runtime.sendMessage.bind(runtime)
    vi.spyOn(runtime, 'sendMessage').mockImplementationOnce(
      (message, reply) => {
        send(message, (response) => {
          if (
            !response.ok ||
            !response.result ||
            typeof response.result !== 'object' ||
            !('pageFactsPriorities' in response.result)
          )
            throw new Error('Expected policy response')
          const result = response.result
          switch (reason) {
            case 'missing implicit':
              reply({
                ok: true,
                result: { ...result, implicitSubmissions: [] },
              })
              break
            case 'missing priority':
              reply({
                ok: true,
                result: { ...result, pageFactsPriorities: [] },
              })
              break
            case 'denied':
              reply({
                ok: true,
                result: { ...result, pageFactsAdmissibility: [false] },
              })
              break
            case 'changed action':
              document
                .querySelector('form')
                ?.setAttribute('action', '/auth/new')
              reply(response)
              break
          }
        })
      },
    )
    await forms.prepareCompanionWorkflowPolicies(hints)
    const [initial, settled] = runtime.policies
    expect(initial?.pageFacts).toHaveLength(1)
    expect(settled?.pageFacts).toHaveLength(1)
    if (reason === 'changed action')
      expect(settled?.pageFacts).not.toEqual(initial?.pageFacts)
    else expect(settled?.pageFacts).toEqual(initial?.pageFacts)
  })

  test.each([2, 3])(
    'a withdrawal during fallback delivery %i keeps the draft unpublished',
    (at) =>
      Effect.runPromise(
        Effect.gen(function* () {
          const runtime = new PageInputRuntime()
          vi.stubGlobal('chrome', { runtime })
          const forms = new PasswordFormWorkflowObservation(globalThis)
          document.body.innerHTML =
            '<form action="/login" method="post"><input autocomplete="username"><input type="password" autocomplete="current-password"></form>'
          yield* Effect.promise(() =>
            passwordFieldDiscovery.prepareCompanionClassification(document),
          )
          let active = true
          const request = { ...hints, isCurrent: () => active }
          const send = runtime.sendMessage.bind(runtime)
          vi.spyOn(runtime, 'sendMessage').mockImplementation(
            (message, reply) => {
              send(message, reply)
              if (runtime.policies.length === 1)
                document
                  .querySelector('form')
                  ?.setAttribute('action', '/login/updated')
              if (runtime.policies.length === at) active = false
            },
          )
          yield* Effect.promise(() =>
            forms.prepareCompanionWorkflowPolicies(request),
          )
          expect(runtime.policies).toHaveLength(at)
          const facts = runtime.policies[1]?.pageFacts[0]
          if (!facts) throw new Error('Expected changed login facts')
          expect(
            forms.authenticationPageObservationFactsIsAdmissible(facts),
          ).toBe(false)
          expect(forms.authenticationImplicitSubmitActuationIsSafe(facts)).toBe(
            false,
          )
          expect(forms.completedWorkflowPreparation).toBe(0)
        }),
      ),
  )

  test('a form removed during settled evaluation sends no empty implicit request', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    renderForms()
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    const controls = Array.from(document.body.childNodes)
    document.body.replaceChildren()
    const send = runtime.sendMessage.bind(runtime)
    vi.spyOn(runtime, 'sendMessage').mockImplementation((message, reply) => {
      send(message, reply)
      if (runtime.policies.length === 1) document.body.append(...controls)
      if (runtime.policies.length === 2) document.body.replaceChildren()
    })
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies[1]?.pageFacts.length).toBeGreaterThan(0)
    expect(runtime.policies).toHaveLength(2)
  })

  test('a login arriving during the first request still receives settled and implicit decisions', async () => {
    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const forms = new PasswordFormWorkflowObservation(globalThis)
    document.body.innerHTML =
      '<form method="post" action="/login"><input autocomplete="username"><input type="password" autocomplete="current-password"><button type="submit">Sign in</button></form>'
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    const login = document.querySelector('form')
    if (!login) throw new Error('Expected a login form')
    login.remove()
    const pending = forms.prepareCompanionWorkflowPolicies(hints)
    document.body.append(login)
    await pending
    const [initial, settled, implicit] = runtime.policies
    expect(initial?.pageFacts).toHaveLength(0)
    expect(settled?.pageFacts).toHaveLength(1)
    expect(implicit?.implicitSubmissions).toHaveLength(1)
    const facts = settled?.pageFacts[0]
    if (!facts) throw new Error('Expected settled login facts')
    expect(forms.authenticationPageObservationFactsIsAdmissible(facts)).toBe(
      true,
    )

    runtime.requests.length = 0
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(1)
    expect(runtime.policies[0]?.pageFacts).toHaveLength(1)
    expect(runtime.policies[0]?.implicitSubmissions).toHaveLength(1)
    const activeFacts = runtime.policies[0]?.pageFacts[0]
    if (!activeFacts) throw new Error('Expected active login facts')
    expect(
      forms.authenticationPageObservationFactsIsAdmissible(activeFacts),
    ).toBe(true)

    login.remove()
    runtime.requests.length = 0
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(0)
    expect(
      forms.authenticationPageObservationFactsIsAdmissible(activeFacts),
    ).toBe(false)
    document.body.append(login)
    await forms.prepareCompanionWorkflowPolicies(hints)
    expect(runtime.policies).toHaveLength(1)
    expect(
      forms.authenticationPageObservationFactsIsAdmissible(activeFacts),
    ).toBe(true)
  })
})

describe('page input classification boundaries', () => {
  test('direct and offscreen classification preserve ordered DOM fields and form-scoped evidence', async () => {
    vi.stubGlobal('chrome', {})
    const direct = discoveredFields(renderForms())
    expect(direct).toEqual({
      usernames: ['address', 'account'],
      codes: ['challenge'],
      scopedEvidence: 'strong',
      pageEvidence: 'explicit',
    })

    const runtime = new PageInputRuntime()
    vi.stubGlobal('chrome', { runtime })
    const directField = vi.spyOn(NookPageInputClassifier, 'classify_page_input')
    const form = renderForms()
    expect(
      passwordFieldDiscovery.findUsernameFields({ root: document }),
    ).toEqual([])
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    expect(discoveredFields(form)).toEqual(direct)
    expect(directField).not.toHaveBeenCalled()
    expect(runtime.requests).toHaveLength(1)
    const [message] = runtime.requests
    expect(message?.origin).toBe(location.origin)
    if (message?.type !== CompanionWasmSessionMessageType.ClassifyPageInputs)
      throw new Error('expected the indexed field batch')
    expect(message.payload.fields.map((field) => field.index)).toEqual([
      0, 1, 2, 3,
    ])
    expect(
      message.payload.fields[0]?.loginContextObservation.advanceControlLabel,
    ).toBe('Continue')
    expect(message.payload.fields[0]?.observation).not.toHaveProperty('value')
    expect(message.payload.labels).toContainEqual({
      kind: CompanionWasmLabelKind.LoginAdvance,
      value: 'Continue',
    })

    const address = form.querySelector('#address')
    if (!(address instanceof HTMLInputElement))
      throw new Error('expected email field')
    address.disabled = true
    await passwordFieldDiscovery.prepareCompanionClassification(document)
    expect(passwordFieldDiscovery.authenticationUsernameEvidence(address)).toBe(
      'absent',
    )
    expect(directField).not.toHaveBeenCalled()
  })

  test('the scalar operation uses supplied login context and the batch derives it from page observations', async () => {
    const email = renderForms().querySelector('#address')
    if (!(email instanceof HTMLInputElement))
      throw new Error('expected email field')
    const observation = {
      ...passwordFieldDiscovery.focusedFieldObservation(email),
      loginContext: true,
    }
    const loginContextObservation = {
      formIdentity: '',
      ancestorIdentities: [],
      advanceControlLabel: '',
      pathContext: '/catalog',
    }
    const scalar = await handleCompanionWasmMessage({
      type: CompanionWasmSessionMessageType.ClassifyPageInputField,
      payload: { observation },
    })
    const batch = await handleCompanionWasmMessage({
      type: CompanionWasmSessionMessageType.ClassifyPageInputs,
      payload: {
        fields: [{ index: 12, observation, loginContextObservation }],
        labels: [],
      },
    })
    expect(scalar._unsafeUnwrap()).toEqual({
      authenticationUsernameEvidence: 'strong',
      looksLikeUsernameField: true,
      looksLikeOneTimeCodeField: false,
    })
    expect(batch._unsafeUnwrap()).toMatchObject({
      fields: [
        {
          index: 12,
          loginContext: false,
          authenticationUsernameEvidence: 'standards-based-email',
        },
      ],
    })
  })

  test('the generated classifier rejects malformed field batches at the WASM boundary', () => {
    const malformed = { fields: [{}], labels: [] }
    expect(() => {
      Reflect.apply(
        NookPageInputClassifier.classify_page_inputs,
        NookPageInputClassifier,
        [malformed],
      )
    }).toThrow('Typed WASM value could not be converted.')
  })
})
