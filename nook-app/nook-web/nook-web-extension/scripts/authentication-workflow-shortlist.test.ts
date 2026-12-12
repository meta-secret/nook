import { WorkflowObservationPass } from '../../nook-web-shared/src/extension/password-form-observation-pass'
import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { Window } from 'happy-dom'
import {
  PasswordAuthenticationWorkflowFormSummary,
  type PasswordAuthenticationWorkflowFormSummaryDependencies,
} from '../../nook-web-shared/src/extension/password-authentication-workflow-form-summary'
import { PasswordFormSummaryObservation } from '../../nook-web-shared/src/extension/password-form-summary-observation'
import { PasswordFormScopeKind } from '../../nook-web-shared/src/extension/password-form-fields'
import { initSync } from '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

const testWindow = new Window()
// eslint-disable-next-line @typescript-eslint/no-unsafe-type-assertion -- happy-dom exposes a separate DOM realm whose document has the same query capabilities.
const isolatedDocument = testWindow.document as unknown as ParentNode
const testBrowser = {
  document: isolatedDocument,
  location: {
    href: testWindow.location.href,
    origin: testWindow.location.origin,
  },
}
const wasmInit: Parameters<typeof initSync>[0] = {
  module: readFileSync(
    new URL(
      '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm_bg.wasm',
      import.meta.url,
    ),
  ),
}
initSync(wasmInit)

const originalChrome = Object.getOwnPropertyDescriptor(globalThis, 'chrome')
const originalLocation = Object.getOwnPropertyDescriptor(globalThis, 'location')
const originalNodeFilter = Object.getOwnPropertyDescriptor(
  globalThis,
  'NodeFilter',
)
const originalHTMLElement = Object.getOwnPropertyDescriptor(
  globalThis,
  'HTMLElement',
)
const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document')

beforeEach(() => {
  Reflect.deleteProperty(globalThis, 'chrome')
  Object.defineProperty(globalThis, 'location', {
    configurable: true,
    value: testWindow.location,
  })
  const NodeFilterDescriptor: PropertyDescriptor = {
    configurable: true,
    value: testWindow.NodeFilter,
  }
  Object.defineProperty(globalThis, 'NodeFilter', NodeFilterDescriptor)
  const HTMLElementDescriptor: PropertyDescriptor = {
    configurable: true,
    value: testWindow.HTMLElement,
  }
  Object.defineProperty(globalThis, 'HTMLElement', HTMLElementDescriptor)
  const documentDescriptor: PropertyDescriptor = {
    configurable: true,
    value: testWindow.document,
  }
  Object.defineProperty(globalThis, 'document', documentDescriptor)
})

afterEach(() => {
  switch (true) {
    case typeof originalDocument === 'object':
      Object.defineProperty(globalThis, 'document', originalDocument)
      break
    case true:
    default:
      Reflect.deleteProperty(globalThis, 'document')
      break
  }
  switch (true) {
    case typeof originalNodeFilter === 'object':
      Object.defineProperty(globalThis, 'NodeFilter', originalNodeFilter)
      break
    case true:
    default:
      Reflect.deleteProperty(globalThis, 'NodeFilter')
      break
  }
  switch (true) {
    case typeof originalHTMLElement === 'object':
      Object.defineProperty(globalThis, 'HTMLElement', originalHTMLElement)
      break
    case true:
    default:
      Reflect.deleteProperty(globalThis, 'HTMLElement')
      break
  }
  if (originalChrome) {
    Object.defineProperty(globalThis, 'chrome', originalChrome)
  } else {
    Reflect.deleteProperty(globalThis, 'chrome')
  }
  if (originalLocation) {
    Object.defineProperty(globalThis, 'location', originalLocation)
  } else {
    Reflect.deleteProperty(globalThis, 'location')
  }
})

function appendLoginForm(id: string, action: string): void {
  const form = testWindow.document.createElement('form')
  form.id = id
  form.setAttribute('action', action)
  const username = testWindow.document.createElement('input')
  username.type = 'email'
  username.name = 'email'
  username.autocomplete = 'username'
  const submit = testWindow.document.createElement('button')
  submit.type = 'submit'
  submit.textContent = 'Sign in'
  form.append(username, submit)
  testWindow.document.body.append(form)
}

describe('authentication workflow shortlist admission', () => {
  test('removes inadmissible destinations before they can crowd out a later login', () => {
    testWindow.document.body.replaceChildren()
    for (let index = 0; index < 40; index += 1) {
      appendLoginForm(
        `oversized-${index}`,
        `https://example.test/login?state=${'a'.repeat(5_000)}`,
      )
    }
    appendLoginForm('valid-login', 'https://example.test/login')

    const summaryObservation = new PasswordFormSummaryObservation(testBrowser)
    let admissionCount = 0
    const dependencies: PasswordAuthenticationWorkflowFormSummaryDependencies =
      {
        browser: { document: testBrowser.document },
        pass: new WorkflowObservationPass(),
        summarizeRoot:
          summaryObservation.summarizeRoot.bind(summaryObservation),
        observationPriority: () => 0,
        observationIsAdmissible: (observation) => {
          admissionCount += 1
          if (observation.formScope.kind !== PasswordFormScopeKind.Owned)
            return false
          return observation.formScope.owner.id === 'valid-login'
        },
        passkeyControlIsSafe: () => false,
      }
    const observations = new PasswordAuthenticationWorkflowFormSummary(
      dependencies,
    ).summarize()

    expect(admissionCount).toBe(41)
    expect(observations).toHaveLength(1)
    expect(
      observations[0]?.formScope.kind === PasswordFormScopeKind.Owned
        ? observations[0].formScope.owner.id
        : false,
    ).toBe('valid-login')
  })
})
