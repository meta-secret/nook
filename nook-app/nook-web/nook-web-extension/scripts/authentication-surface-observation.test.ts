import { afterEach, expect, spyOn, test } from 'bun:test'
import { Window } from 'happy-dom'
import { authenticationFactObserverOptions } from '../../nook-web-shared/src/extension/authentication-fact-attributes'
import {
  IdleAuthenticationFields,
  idleDiscoveryChanges,
} from '../src/content/autofill/idle-authentication-fields'
import { companionWasmReady } from '../../nook-web-shared/src/extension/companion-ready'
import { emptyPasswordFormSummary } from '../../nook-web-shared/src/extension/password-form-summary-state'
import {
  PasswordFormScopeKind,
  type PasswordFormObservation,
} from '../../nook-web-shared/src/extension/password-forms'

type SiteMutationBrowserGlobals = Pick<
  Window,
  | 'document'
  | 'Element'
  | 'Node'
  | 'Text'
  | 'HTMLElement'
  | 'HTMLFormElement'
  | 'MutationObserver'
  | 'NodeFilter'
  | 'HTMLButtonElement'
  | 'HTMLInputElement'
  | 'HTMLLabelElement'
> & { window: Window }

await companionWasmReady

/** Renders an owned sign-in form and records the page's next mutations. */
class SiteMutationFixture {
  private readonly previous = {
    window: globalThis.window,
    document: globalThis.document,
    Element: globalThis.Element,
    Node: globalThis.Node,
    Text: globalThis.Text,
    HTMLElement: globalThis.HTMLElement,
    HTMLFormElement: globalThis.HTMLFormElement,
    MutationObserver: globalThis.MutationObserver,
    NodeFilter: globalThis.NodeFilter,
    HTMLButtonElement: globalThis.HTMLButtonElement,
    HTMLInputElement: globalThis.HTMLInputElement,
    HTMLLabelElement: globalThis.HTMLLabelElement,
  }
  private readonly browser = new Window()

  install(): this {
    const browser = this.browser
    const installed: SiteMutationBrowserGlobals = {
      window: browser,
      document: browser.document,
      Element: browser.Element,
      Node: browser.Node,
      Text: browser.Text,
      HTMLElement: browser.HTMLElement,
      HTMLFormElement: browser.HTMLFormElement,
      MutationObserver: browser.MutationObserver,
      NodeFilter: browser.NodeFilter,
      HTMLButtonElement: browser.HTMLButtonElement,
      HTMLInputElement: browser.HTMLInputElement,
      HTMLLabelElement: browser.HTMLLabelElement,
    }
    Object.assign(globalThis, installed)
    document.body.innerHTML =
      '<main><form method="post"><input id="usernameEntry" type="email" autocomplete="username webauthn"><button type="submit">Next</button></form></main>'
    return this
  }

  restore(): void {
    Object.assign(globalThis, this.previous)
  }

  workflow(): PasswordFormObservation {
    const form = document.querySelector('form')
    if (!(form instanceof HTMLFormElement)) throw new Error('Expected form')
    return {
      root: document,
      formScope: { kind: PasswordFormScopeKind.Owned, owner: form },
      summary: emptyPasswordFormSummary,
    }
  }

  records(mutate: () => void): Promise<MutationRecord[]> {
    const observerOptions: MutationObserverInit = {
      childList: true,
      subtree: true,
    }
    const observed = new Promise<MutationRecord[]>((resolve) => {
      const observer = new MutationObserver((records) => {
        observer.disconnect()
        resolve(records)
      })
      observer.observe(document.documentElement, observerOptions)
    })
    mutate()
    return observed
  }
}

let fixture = new SiteMutationFixture()

afterEach(() => {
  fixture.restore()
})

test('idle feed updates reuse field discovery until a login form appears', () => {
  fixture = new SiteMutationFixture().install()
  const feed = document.createElement('section')
  document.body.replaceChildren(feed)
  const fields = new IdleAuthenticationFields(document)
  const observer = new MutationObserver(() => {})
  const options: MutationObserverInit = {
    ...authenticationFactObserverOptions,
    attributeFilter: [...authenticationFactObserverOptions.attributeFilter],
  }
  observer.observe(document.documentElement, options)
  const inputs = spyOn(document, 'getElementsByTagName')
  const queries = spyOn(document, 'querySelectorAll')
  try {
    for (let index = 0; index < 32; index++) {
      feed.className = `page-${index}`
      feed.append(document.createElement('button'))
      const changes = idleDiscoveryChanges(observer.takeRecords())
      expect(changes.length).toBeGreaterThan(0)
      expect(fields.changed(changes)).toBe(false)
    }
    expect(inputs).toHaveBeenCalledTimes(1)
    expect(queries).toHaveBeenCalledTimes(0)

    const form = document.createElement('form')
    form.innerHTML = '<input type="password"><button>Sign in</button>'
    document.body.append(form)
    expect(fields.changed(idleDiscoveryChanges(observer.takeRecords()))).toBe(
      true,
    )
    form.className = 'visible'
    expect(fields.changed(idleDiscoveryChanges(observer.takeRecords()))).toBe(
      true,
    )
    form.remove()
    expect(fields.changed(idleDiscoveryChanges(observer.takeRecords()))).toBe(
      true,
    )
    feed.className = 'next'
    expect(fields.changed(idleDiscoveryChanges(observer.takeRecords()))).toBe(
      false,
    )
  } finally {
    observer.disconnect()
    inputs.mockRestore()
    queries.mockRestore()
  }
})

test('page-level nodes beside a rendered form rescan without remounting it', async () => {
  fixture = new SiteMutationFixture().install()
  const { authenticationSurfaceObservation } =
    await import('../src/content/autofill/authentication-surface-observation')
  type ImpactRequest = Parameters<
    typeof authenticationSurfaceObservation.authenticationMutationImpact
  >[0]
  const host = document.createElement('iframe')
  document.documentElement.append(host)
  const toast = document.createElement('div')
  const removedHost = await fixture.records(() => host.remove())
  const appendedToast = await fixture.records(() => document.body.append(toast))
  for (const records of [removedHost, appendedToast]) {
    const request: ImpactRequest = {
      records,
      mountedHost: false,
      renderedWorkflow: fixture.workflow(),
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request)
        .shouldRemountRenderedWorkflow,
    ).toBe(false)
  }
  const form = document.querySelector('form')
  if (!(form instanceof HTMLFormElement)) throw new Error('Expected form')
  const addedControl = await fixture.records(() =>
    form.append(document.createElement('input')),
  )
  const controlRequest: ImpactRequest = {
    records: addedControl,
    mountedHost: false,
    renderedWorkflow: fixture.workflow(),
  }
  expect(
    authenticationSurfaceObservation.authenticationMutationImpact(
      controlRequest,
    ),
  ).toEqual({ shouldRemountRenderedWorkflow: true, shouldScheduleScan: true })
})

test('viewport work follows only the mounted widget, including replacement', async () => {
  fixture = new SiteMutationFixture().install()
  const { widgetState } = await import('../src/content/autofill/state')
  const { authenticationWidgetPosition } =
    await import('../src/content/autofill/widget-position')
  const first = document.createElement('aside')
  const next = document.createElement('aside')
  document.body.append(first, next)
  const firstRect = spyOn(first, 'getBoundingClientRect')
  const nextRect = spyOn(next, 'getBoundingClientRect')
  try {
    authenticationWidgetPosition.watchViewport(widgetState.attachHost(first))
    window.dispatchEvent(new window.Event('resize'))
    expect(firstRect).toHaveBeenCalledTimes(1)
    expect(first.style.left).toBe('8px')
    expect(first.style.top).toBe('8px')
    authenticationWidgetPosition.watchViewport(widgetState.attachHost(next))
    document.body.dispatchEvent(new window.Event('scroll'))
    expect(firstRect).toHaveBeenCalledTimes(1)
    expect(nextRect).toHaveBeenCalledTimes(1)
    widgetState.clearRenderedWidget()
    window.dispatchEvent(new window.Event('resize'))
    document.body.dispatchEvent(new window.Event('scroll'))
    expect(firstRect).toHaveBeenCalledTimes(1)
    expect(nextRect).toHaveBeenCalledTimes(1)
  } finally {
    widgetState.clearRenderedWidget()
  }
})
