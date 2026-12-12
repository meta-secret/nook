import type { LoginCredentials } from '../../../../nook-web-shared/src/extension/password-forms'
import type { AuthenticationMutationBatch } from '../../../../nook-web-shared/src/extension/authentication-fact-attributes'
import type { LoginSubmissionIntent } from '../../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { Schema } from 'effect'
import {
  LoginSubmissionDomObservationKind,
  LoginSubmissionDomSensor,
  type LoginSubmissionDomObservation,
  type LoginSubmissionCredentialIndices,
} from '../../../../nook-web-extension/src/content/autofill/login-submission-dom-sensor'

/** Simulates trusted Chrome input at the DOM sensor boundary. */
class LoginSubmissionDomFixture {
  private readonly sensor = new LoginSubmissionDomSensor()
  private observation: LoginSubmissionDomObservation = {
    kind: LoginSubmissionDomObservationKind.Ignored,
  }
  constructor() {
    this.sensor.rememberPasswordFields()
  }

  rememberPasswordMutations(records: AuthenticationMutationBatch): void {
    this.sensor.rememberPasswordMutations(records)
  }

  expectRememberedPassword(): void {
    const observation = this.enter('#password')
    switch (observation.kind) {
      case LoginSubmissionDomObservationKind.Ignored:
        throw new Error('expected a password snapshot')
      case LoginSubmissionDomObservationKind.Observed:
        break
    }
    expect(
      observation.snapshot.captureRecord().fields[1]?.password_history,
    ).toBe('PreviouslyPassword')
    observation.snapshot.dispose()
  }

  click(selector: string): LoginSubmissionDomObservation {
    const options: MouseEventInit = { bubbles: true }
    const event = new MouseEvent('click', options)
    const request: LoginSubmissionDomDispatch = { selector, event }
    return this.dispatch(request)
  }

  enter(selector: string): LoginSubmissionDomObservation {
    const options: KeyboardEventInit = { key: 'Enter', bubbles: true }
    const event = new KeyboardEvent('keydown', options)
    const request: LoginSubmissionDomDispatch = { selector, event }
    return this.dispatch(request)
  }

  private dispatch({
    selector,
    event,
  }: LoginSubmissionDomDispatch): LoginSubmissionDomObservation {
    const target = Schema.decodeUnknownSync(Schema.instanceOf(HTMLElement))(
      document.querySelector(selector),
    )
    const trust: PropertyDescriptor = { value: true }
    Object.defineProperty(event, 'isTrusted', trust)
    const options: AddEventListenerOptions = { once: true }
    target.addEventListener(
      event.type,
      (received) => {
        this.observation = this.sensor.observe(received)
      },
      options,
    )
    target.dispatchEvent(event)
    return this.observation
  }
}

type LoginSubmissionDomDispatch = {
  readonly selector: string
  readonly event: Event
}

afterEach(() => {
  vi.restoreAllMocks()
  document.body.replaceChildren()
})

describe('submitted login DOM snapshot', () => {
  test('player and single-field search controls do not collect login snapshots', () => {
    document.body.innerHTML = `<main><section><input type="range"><input type="range">
      <div><div><div><div><button id="play">Play</button></div></div></div></div>
      </section><form><input type="search"><button id="search" type="button">Search</button></form></main>`
    const fixture = new LoginSubmissionDomFixture()
    const pageQueries = vi.spyOn(document, 'querySelectorAll')
    const subtreeQueries = vi.spyOn(Element.prototype, 'querySelectorAll')
    let captures = 0
    for (let i = 0; i < 24; i++) {
      for (const selector of ['#play', '#search']) {
        const result = fixture.click(selector)
        if (result.kind === LoginSubmissionDomObservationKind.Observed) {
          captures++
          result.snapshot.dispose()
        }
      }
    }
    const inputQueries = subtreeQueries.mock.calls.filter(
      ([selector]) => selector === 'input',
    ).length
    expect(captures).toBe(0)
    expect(pageQueries).not.toHaveBeenCalled()
    expect(inputQueries).toBe(0)
  })

  test('does not discover document password fields again for unrelated updates', () => {
    const updates = document.createElement('div')
    document.body.append(updates)
    const fixture = new LoginSubmissionDomFixture()
    const observer = new MutationObserver(() => {})
    const options: MutationObserverInit = { childList: true }
    observer.observe(updates, options)
    const queries = vi.spyOn(document, 'querySelectorAll')
    const leaf = document.createElement('span')
    const leafQueries = vi.spyOn(leaf, 'querySelectorAll')
    for (let update = 0; update < 8; update += 1) {
      leaf.textContent = `Video progress ${update}`
      updates.replaceChildren(leaf)
      fixture.rememberPasswordMutations(observer.takeRecords())
    }
    observer.disconnect()
    expect(queries).not.toHaveBeenCalled()
    expect(leafQueries).not.toHaveBeenCalled()
  })

  test('a repeatedly moved nested password is remembered while detached', () => {
    const fixture = new LoginSubmissionDomFixture()
    const observer = new MutationObserver(() => {})
    const options: MutationObserverInit = { childList: true, subtree: true }
    observer.observe(document.body, options)
    const section = document.createElement('section')
    document.body.append(section)
    const form = document.createElement('form')
    section.append(form)
    form.innerHTML =
      '<input autocomplete="username"><input id="password" type="password">'
    const password = form.querySelector('#password')
    if (!(password instanceof HTMLInputElement))
      throw new Error('Missing password')
    for (let index = 0; index < 50; index++) {
      section.remove()
      document.body.append(section)
    }
    section.remove()
    const queries = vi.spyOn(Element.prototype, 'querySelectorAll')
    fixture.rememberPasswordMutations(observer.takeRecords())
    observer.disconnect()
    expect(queries).toHaveBeenCalledTimes(1)
    password.type = 'text'
    document.body.append(section)
    fixture.expectRememberedPassword()
  })

  test('preserves a prior password type revealed during its insertion delivery', () => {
    const fixture = new LoginSubmissionDomFixture()
    const observer = new MutationObserver(() => {})
    const options: MutationObserverInit = {
      childList: true,
      subtree: true,
      attributes: true,
      attributeOldValue: true,
    }
    observer.observe(document.body, options)
    const form = document.createElement('form')
    document.body.append(form)
    form.innerHTML =
      '<input autocomplete="username"><input id="password" type="password">'
    const password = form.querySelector('#password')
    if (!(password instanceof HTMLInputElement))
      throw new Error('Missing password')
    password.type = 'text'
    fixture.rememberPasswordMutations(observer.takeRecords())
    observer.disconnect()
    fixture.expectRememberedPassword()
  })

  test('remembers a dynamic password field under its latest password identity', () => {
    const fixture = new LoginSubmissionDomFixture()
    const observer = new MutationObserver(() => {})
    const options: MutationObserverInit = {
      attributes: true,
      attributeOldValue: true,
      childList: true,
      subtree: true,
    }
    observer.observe(document.body, options)
    document.body.innerHTML = `<form>
      <input autocomplete="username" />
      <input id="password" type="password" />
    </form>`
    const password = Schema.decodeUnknownSync(
      Schema.instanceOf(HTMLInputElement),
    )(document.querySelector('#password'))
    fixture.rememberPasswordMutations(observer.takeRecords())
    fixture.expectRememberedPassword()
    password.name = 'sign-in-field'
    fixture.rememberPasswordMutations(observer.takeRecords())
    fixture.expectRememberedPassword()
    password.type = 'text'
    fixture.rememberPasswordMutations(observer.takeRecords())
    observer.disconnect()

    fixture.expectRememberedPassword()
  })

  test('captures values before JavaScript clears and replaces form-less fields', () => {
    document.body.innerHTML = `<main><div class="login">
      <input autocomplete="username" value="submitted-user" />
      <input type="password" autocomplete="current-password" value="  submitted-password  " />
      <button type="button"><span id="activate">Sign in</span></button>
    </div></main>`
    const fixture = new LoginSubmissionDomFixture()
    const observation = fixture.click('#activate')
    switch (observation.kind) {
      case LoginSubmissionDomObservationKind.Ignored:
        throw new Error('expected a control submission snapshot')
      case LoginSubmissionDomObservationKind.Observed:
        break
    }
    document.body.replaceChildren()
    const indices: LoginSubmissionCredentialIndices = {
      usernameIndex: 0,
      passwordIndex: 1,
    }
    const expectedCredentials: LoginCredentials = {
      username: 'submitted-user',
      password: '  submitted-password  ',
    }
    expect(observation.snapshot.credentials(indices)).toEqual(
      expectedCredentials,
    )
    observation.snapshot.dispose()
    expect(observation.snapshot.captureRecord().fields).toEqual([])
  })

  test('Enter collects only inputs in the targeted form and observes a shown password', () => {
    document.body.innerHTML = `<form id="first">
      <input autocomplete="username" value="first-user" />
      <input id="password" type="text" autocomplete="current-password" value="first-password" />
    </form><form id="other">
      <input autocomplete="username" value="other-user" />
      <input type="password" value="other-password" />
    </form>`
    const fixture = new LoginSubmissionDomFixture()
    const observation = fixture.enter('#password')
    switch (observation.kind) {
      case LoginSubmissionDomObservationKind.Ignored:
        throw new Error('expected an Enter snapshot')
      case LoginSubmissionDomObservationKind.Observed:
        break
    }
    const indices: LoginSubmissionCredentialIndices = {
      usernameIndex: 0,
      passwordIndex: 1,
    }
    const expectedCredentials: LoginCredentials = {
      username: 'first-user',
      password: 'first-password',
    }
    expect(observation.snapshot.credentials(indices)).toEqual(
      expectedCredentials,
    )
    expect(observation.snapshot.captureRecord().fields[1]?.input_type).toBe(
      'text',
    )
    observation.snapshot.dispose()
  })

  test('separate form-less containers keep their credential values separate', () => {
    document.body.innerHTML = `<main><section>
      <input autocomplete="username" value="first-user" />
      <input type="password" value="first-password" />
      <button id="first" type="button">Sign in</button>
    </section><section>
      <input autocomplete="username" value="other-user" />
      <input type="password" value="other-password" />
      <button type="button">Sign in</button>
    </section></main>`
    const fixture = new LoginSubmissionDomFixture()
    const observation = fixture.click('#first')
    switch (observation.kind) {
      case LoginSubmissionDomObservationKind.Ignored:
        throw new Error('expected scoped form-less snapshot')
      case LoginSubmissionDomObservationKind.Observed:
        break
    }
    const indices: LoginSubmissionCredentialIndices = {
      usernameIndex: 0,
      passwordIndex: 1,
    }
    const expectedCredentials: LoginCredentials = {
      username: 'first-user',
      password: 'first-password',
    }
    expect(observation.snapshot.credentials(indices)).toEqual(
      expectedCredentials,
    )
    observation.snapshot.dispose()
  })

  test('a nearer pair of player sliders cannot select credentials from an outer scope', () => {
    document.body.innerHTML =
      '<section><input autocomplete="username" value="user"><input type="password" value="pw"><div><input type="range"><input type="range"><button id="play">Play</button></div></section>'
    const fixture = new LoginSubmissionDomFixture()
    expect(fixture.click('#play').kind).toBe(
      LoginSubmissionDomObservationKind.Ignored,
    )
  })

  test('typing focus and widget clicks do not create submission snapshots', () => {
    document.body.innerHTML = `<main>
      <input autocomplete="username" /><input type="password" />
      <div id="nook-auth-widget"><button id="save" type="button">Save</button></div>
    </main>`
    const sensor = new LoginSubmissionDomSensor()
    expect(sensor.observe(new Event('input')).kind).toBe(
      LoginSubmissionDomObservationKind.Ignored,
    )
    expect(sensor.observe(new Event('focusin')).kind).toBe(
      LoginSubmissionDomObservationKind.Ignored,
    )
    const fixture = new LoginSubmissionDomFixture()
    expect(fixture.click('#save').kind).toBe(
      LoginSubmissionDomObservationKind.Ignored,
    )
  })

  test('does not combine credentials from separate incomplete semantic containers', () => {
    document.body.innerHTML =
      '<main><section><input autocomplete="username" value="other-user"></section><section><input type="password" value="secret"><button id="login" type="button">Sign in</button></section></main>'
    const fixture = new LoginSubmissionDomFixture()
    expect(fixture.click('#login').kind).toBe(
      LoginSubmissionDomObservationKind.Ignored,
    )
  })

  test('retains the pre-handler intent context and drains a transition occurring during staging', () => {
    document.body.innerHTML =
      '<main id="signup"><input autocomplete="username"><input type="password"><h1>Create account</h1><button id="submit" type="button">Create account</button></main>'
    const fixture = new LoginSubmissionDomFixture()
    const observation = fixture.click('#submit')
    switch (observation.kind) {
      case LoginSubmissionDomObservationKind.Observed:
        break
      case LoginSubmissionDomObservationKind.Ignored:
        throw new Error('expected submission snapshot')
    }
    document.querySelector('main')?.replaceChildren()
    const expectedIntent: Pick<LoginSubmissionIntent, 'control_label'> = {
      control_label: 'Create account',
    }
    expect(observation.snapshot.intent()).toMatchObject(expectedIntent)
    expect(
      observation.snapshot.intent().context.ceremony.authenticationContext
        ?.formIdentity,
    ).toContain('Create account')
    expect(observation.snapshot.mutationOccurred()).toBe(true)
    observation.snapshot.dispose()
  })
})
