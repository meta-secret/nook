import { afterEach, describe, expect, test, vi } from 'vitest'
import type { PasswordFormObservation } from '../../../../nook-web-shared/src/extension/password-forms'
import { PasswordFormScopeKind } from '../../../../nook-web-shared/src/extension/password-form-fields'
import {
  AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER,
  authenticationSurfaceObservation,
} from '../../../../nook-web-extension/src/content/autofill/authentication-surface-observation'

class TestNodeList implements NodeList {
  readonly [index: number]: Node
  readonly length: number

  constructor(private readonly nodes: Node[]) {
    this.length = nodes.length
    for (const [index, node] of nodes.entries())
      Object.defineProperty(this, index, { value: node })
  }

  item(index: number) {
    const node = this.nodes.at(index)
    return node ? node : document.querySelector('[data-absent-node]')
  }

  forEach(
    callback: (value: Node, key: number, parent: NodeList) => void,
    thisArg?: NodeList,
  ): void {
    this.nodes.forEach((node, index) =>
      callback.call(thisArg, node, index, this),
    )
  }

  [Symbol.iterator](): ArrayIterator<Node> {
    return this.nodes.values()
  }

  entries(): ArrayIterator<[number, Node]> {
    return this.nodes.entries()
  }

  keys(): ArrayIterator<number> {
    return this.nodes.keys()
  }

  values(): ArrayIterator<Node> {
    return this.nodes.values()
  }
}

type TestMutationRecordState = {
  type: MutationRecordType
  target: Node
  addedNodes?: Node[]
  removedNodes?: Node[]
}

class TestMutationRecord implements MutationRecord {
  readonly addedNodes: NodeList
  readonly attributeName = ''
  readonly attributeNamespace = ''
  readonly nextSibling
  readonly oldValue = ''
  readonly previousSibling
  readonly removedNodes: NodeList
  readonly target: Node
  readonly type: MutationRecordType

  constructor(state: TestMutationRecordState) {
    this.addedNodes = new TestNodeList(state.addedNodes ? state.addedNodes : [])
    this.nextSibling = state.target.nextSibling
    this.previousSibling = state.target.previousSibling
    this.removedNodes = new TestNodeList(
      state.removedNodes ? state.removedNodes : [],
    )
    this.target = state.target
    this.type = state.type
  }
}

function childListMutation(
  target: Node,
  addedNodes: Node[] = [],
  removedNodes: Node[] = [],
): MutationRecord {
  return new TestMutationRecord({
    type: 'childList',
    target,
    addedNodes,
    removedNodes,
  })
}

function attributeMutation(target: Node): MutationRecord {
  return new TestMutationRecord({ type: 'attributes', target })
}

function observation(
  form: HTMLFormElement,
  root: ParentNode = document,
): PasswordFormObservation {
  return {
    root,
    formScope: { kind: PasswordFormScopeKind.Owned, owner: form },
    summary: {
      passwordFieldCount: 1,
      currentPasswordFieldCount: 1,
      newPasswordFieldCount: 0,
      genericPasswordFieldCount: 0,
      usernameFieldCount: 1,
      oneTimeCodeFieldCount: 0,
      manualCheckpointPresent: false,
      passkeyControlPresent: false,
      formCount: 1,
      observedAt: 1,
    },
  }
}

afterEach(() => {
  vi.restoreAllMocks()
  document.body.replaceChildren()
})

describe('authentication surface mutation filtering', () => {
  test('checks document-wide dependencies once for a burst of unrelated text updates', () => {
    document.body.innerHTML = `
      <button aria-labelledby="control-label">Browse</button>
      <span id="control-label">Browse videos</span>
    `
    const feed = document.createElement('main')
    feed.id = 'feed'
    document.body.prepend(feed)
    const records: MutationRecord[] = []
    for (let update = 0; update < 64; update += 1) {
      const tile = document.createElement('div')
      tile.append(document.createElement('img'))
      const counter = document.createElement('span')
      counter.id = `counter-${update}`
      const counterValue = document.createElement('span')
      const copy = document.createTextNode('Video progress')
      counterValue.append(copy)
      counter.append(counterValue)
      tile.append(counter)
      feed.append(tile)
      const mutation: TestMutationRecordState = {
        type: 'characterData',
        target: copy,
      }
      records.push(new TestMutationRecord(mutation))
      counter.style.opacity = '0.5'
      records.push(attributeMutation(counter))
    }
    const queries = vi.spyOn(document, 'querySelectorAll')
    const request: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = { records, mountedHost: false, renderedWorkflow: false }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request),
    ).toEqual({
      shouldRemountRenderedWorkflow: false,
      shouldScheduleScan: false,
    })
    // Happy DOM resolves styles with its own document query.
    const dependencyQueries = queries.mock.calls.filter(
      ([selector]) => selector !== 'style,link[rel="stylesheet"]',
    )
    expect(dependencyQueries.length).toBeLessThanOrEqual(5)
  })

  test.each([false, true])(
    'bounds sibling label searches during a burst of style changes (labelled control: %s)',
    (labelled) => {
      if (labelled) {
        document.body.innerHTML = `
          <button aria-labelledby="control-label"></button>
          <span id="control-label">Continue</span>
        `
      }
      const feed = document.createElement('main')
      document.body.append(feed)
      for (let index = 0; index < 64; index += 1) {
        const tile = document.createElement('div')
        tile.id = 'tile-' + index
        feed.append(tile)
      }
      const observer = new MutationObserver(() => {})
      observer.observe(feed, { attributes: true, subtree: true })
      for (const tile of feed.children)
        tile.setAttribute('style', 'opacity: 0.5')
      const records = observer.takeRecords()
      observer.disconnect()
      expect(records).toHaveLength(64)
      const queries = vi.spyOn(feed, 'querySelectorAll')
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = { records, mountedHost: false, renderedWorkflow: false }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(false)
      const searches = queries.mock.calls.filter(
        ([selector]) => selector === '[id]',
      )
      expect(searches.length).toBeLessThanOrEqual(labelled ? 1 : 0)
    },
  )

  test('a repeated target retains earlier label IDs and removed label subtrees', () => {
    document.body.innerHTML = '<button aria-labelledby="step-label"></button>'
    const feed = document.createElement('main')
    const tile = document.createElement('div')
    feed.append(tile)
    document.body.append(feed)
    const observer = new MutationObserver(() => {})
    observer.observe(feed, {
      attributes: true,
      attributeOldValue: true,
      childList: true,
      subtree: true,
    })
    function expectLabelScan() {
      const records = observer.takeRecords()
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = { records, mountedHost: false, renderedWorkflow: false }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
    tile.id = 'step-label'
    tile.id = 'unrelated'
    expectLabelScan()
    const caption = document.createElement('span')
    caption.id = 'step-label'
    tile.append(caption)
    observer.takeRecords()
    tile.remove()
    expectLabelScan()
    observer.disconnect()
  })

  test('retains the panel for identical adornment writes but invalidates a hidden input', () => {
    const form = document.createElement('form')
    const input = document.createElement('input')
    input.type = 'email'
    input.setAttribute('style', 'padding-right: 35px !important;')
    form.append(input)
    document.body.append(form)
    const observer = new MutationObserver(() => {})
    observer.observe(form, {
      attributes: true,
      attributeOldValue: true,
      subtree: true,
    })
    input.setAttribute('style', 'padding-right: 35px !important;')
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact({
        records: observer.takeRecords(),
        mountedHost: false,
        renderedWorkflow: observation(form),
      }),
    ).toEqual({
      shouldRemountRenderedWorkflow: false,
      shouldScheduleScan: false,
    })
    input.setAttribute('style', 'display: none;')
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact({
        records: observer.takeRecords(),
        mountedHost: false,
        renderedWorkflow: observation(form),
      }),
    ).toEqual({ shouldRemountRenderedWorkflow: true, shouldScheduleScan: true })
    input.setAttribute('style', 'padding-right: 35px !important;')
    input.setAttribute('style', 'display: none;')
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact({
        records: observer.takeRecords(),
        mountedHost: false,
        renderedWorkflow: observation(form),
      }),
    ).toEqual({ shouldRemountRenderedWorkflow: true, shouldScheduleScan: true })
    observer.disconnect()
  })
  test('schedules a fresh scan for visible QR instruction text but ignores unrelated and widget text', () => {
    document.body.innerHTML = `
      <section><h2 id="instructions">Use your Microsoft account</h2><canvas width="120" height="120"></canvas></section>
      <p id="unrelated">Account details</p>
      <aside id="nook-auth-widget"><p id="widget-copy">Ready to sign in</p></aside>
    `
    const instructions = document.querySelector('#instructions')
    const canvas = document.querySelector('canvas')
    const unrelated = document.querySelector('#unrelated')
    const host = document.querySelector<HTMLElement>('#nook-auth-widget')
    const widgetCopy = document.querySelector('#widget-copy')
    if (!instructions || !canvas || !unrelated || !host || !widgetCopy)
      throw new Error('expected instruction mutation fixture')
    for (const element of [instructions, canvas]) {
      Object.defineProperty(element, 'getBoundingClientRect', {
        value: () => new DOMRect(10, 10, 120, 120),
      })
    }
    const text = instructions.firstChild
    if (!(text instanceof Text)) throw new Error('expected instruction text')
    for (const record of [
      childListMutation(instructions, [text]),
      new TestMutationRecord({ type: 'characterData', target: text }),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = { records: [record], mountedHost: host, renderedWorkflow: false }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
    for (const target of [unrelated, widgetCopy]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [childListMutation(target, [...target.childNodes])],
        mountedHost: host,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(false)
    }
  })

  test('ignores mutations owned entirely by the mounted extension widget', () => {
    const host = document.createElement('section')
    const child = document.createElement('button')
    host.append(child)

    const childAttributeRequest: Parameters<
      typeof authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget
    >[0] = { record: attributeMutation(child), mountedHost: host }
    expect(
      authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget(
        childAttributeRequest,
      ),
    ).toBe(true)

    const hostInsertionRequest: Parameters<
      typeof authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget
    >[0] = {
      record: childListMutation(document.body, [host]),
      mountedHost: host,
    }
    expect(
      authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget(
        hostInsertionRequest,
      ),
    ).toBe(true)

    const formInsertionRequest: Parameters<
      typeof authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget
    >[0] = {
      record: childListMutation(document.body, [
        document.createElement('form'),
      ]),
      mountedHost: host,
    }
    expect(
      authenticationSurfaceObservation.mutationBelongsOnlyToMountedWidget(
        formInsertionRequest,
      ),
    ).toBe(false)
  })

  test('remounts for external controls and their native labels', () => {
    document.body.innerHTML = `
      <form id="login"><input autocomplete="username" /></form>
      <label id="submit-label" for="submit">Account action</label>
      <button id="submit" form="login" type="submit">Sign in</button>
    `
    const form = document.querySelector<HTMLFormElement>('#login')
    const submit = document.querySelector<HTMLButtonElement>('#submit')
    const label = document.querySelector<HTMLLabelElement>('#submit-label')
    const labelText = label?.firstChild
    if (!form || !submit || !label || !(labelText instanceof Text)) {
      throw new Error('expected form fixture')
    }

    for (const record of [
      attributeMutation(submit),
      attributeMutation(label),
      new TestMutationRecord({ type: 'characterData', target: labelText }),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [record],
        mountedHost: false,
        renderedWorkflow: observation(form),
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldRemountRenderedWorkflow,
      ).toBe(true)
    }
  })

  test('bounds invalidation while retaining explicit owner and label dependencies', () => {
    document.body.innerHTML = `<form id="login" action="/login"><header><input id="search" /><span id="username-label">Account</span></header>
      <main class="login-panel"><input aria-labelledby="username-label" autocomplete="username" /><input type="password" /></main>
      <footer><button type="submit">Subscribe</button></footer></form>`
    const form = document.querySelector<HTMLFormElement>('#login')
    const root = document.querySelector<HTMLElement>('.login-panel')
    const search = document.querySelector<HTMLInputElement>('#search')
    const label = document.querySelector<HTMLElement>('#username-label')
    if (!form || !root || !search || !label) {
      throw new Error('expected bounded mutation fixture')
    }
    const renderedWorkflow = observation(form, root)
    const insertedSearch = document.createElement('input')
    const impact = (record: MutationRecord) =>
      authenticationSurfaceObservation.authenticationMutationImpact({
        records: [record],
        mountedHost: false,
        renderedWorkflow,
      }).shouldRemountRenderedWorkflow

    expect(impact(attributeMutation(search))).toBe(false)
    expect(impact(childListMutation(form, [insertedSearch]))).toBe(false)
    expect(impact(attributeMutation(form))).toBe(true)
    expect(impact(attributeMutation(label))).toBe(true)
  })

  test('observes submit destination changes', () => {
    expect(AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER).toContain('action')
    expect(AUTHENTICATION_MUTATION_ATTRIBUTE_FILTER).toContain('formaction')
  })

  test('keeps the rendered workflow mounted for unrelated controls', () => {
    document.body.innerHTML = `
      <form id="login"><input type="password" /></form>
      <button id="navigation">Next slide</button>
    `
    const form = document.querySelector<HTMLFormElement>('#login')
    const navigation = document.querySelector<HTMLButtonElement>('#navigation')
    if (!form || !navigation) throw new Error('expected mutation fixture')
    const request: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [attributeMutation(navigation)],
      mountedHost: false,
      renderedWorkflow: observation(form),
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request),
    ).toEqual({
      shouldRemountRenderedWorkflow: false,
      shouldScheduleScan: true,
    })
  })

  test('ignores unrelated prose and a detached Nook host', () => {
    const paragraph = document.createElement('p')
    const prose = document.createTextNode('12:01')
    paragraph.append(prose)
    document.body.append(paragraph)
    const textMutation = new TestMutationRecord({
      type: 'characterData',
      target: prose,
    })
    const detachedHost = document.createElement('section')
    detachedHost.id = 'nook-auth-widget'
    const hostRemoval = childListMutation(document.body, [], [detachedHost])
    const paragraphInsertion = childListMutation(document.body, [paragraph])
    for (const record of [textMutation, paragraphInsertion, hostRemoval]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [record],
        mountedHost: false,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(false)
    }
  })

  test('rescans controls and forms without treating prose as auth evidence', () => {
    const form = document.createElement('form')
    form.innerHTML = '<input type="password" />'
    const formInsertion: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [childListMutation(document.body, [form])],
      mountedHost: false,
      renderedWorkflow: false,
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(
        formInsertion,
      ).shouldScheduleScan,
    ).toBe(true)

    const prose = document.createElement('div')
    prose.textContent = 'Marketing copy changed'
    const proseInsertion: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [childListMutation(document.body, [prose])],
      mountedHost: false,
      renderedWorkflow: false,
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(
        proseInsertion,
      ).shouldScheduleScan,
    ).toBe(false)
  })

  test('rescans dynamically inserted passkey links and QR evidence', () => {
    const passkeyLink = document.createElement('a')
    passkeyLink.href = '/passkey'
    passkeyLink.setAttribute('aria-label', 'Use passkey')
    const qrImage = document.createElement('img')
    qrImage.alt = 'Authenticator QR code'

    for (const evidence of [passkeyLink, qrImage]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [childListMutation(document.body, [evidence])],
        mountedHost: false,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
  })

  test('rescans when a portaled authenticator setup dialog with an inline SVG QR opens or closes', () => {
    const dialog = document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    dialog.setAttribute('aria-modal', 'true')
    dialog.innerHTML = `
      <div>Update authenticator app</div>
      <div>Scan this QR code to set up your account using your preferred authenticator app.</div>
      <svg viewBox="0 0 29 29"><path d="M0 0h7v7H0z"/></svg>
    `
    document.body.append(dialog)
    for (const record of [
      childListMutation(document.body, [dialog]),
      childListMutation(document.body, [], [dialog]),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = { records: [record], mountedHost: false, renderedWorkflow: false }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
  })

  test('rescans dynamically inserted and updated CAPTCHA frames', () => {
    const insertedFrame = document.createElement('iframe')
    insertedFrame.src = 'about:blank#recaptcha'
    const updatedFrame = document.createElement('iframe')
    updatedFrame.src = 'about:blank'
    updatedFrame.title = 'Complete CAPTCHA'

    for (const record of [
      childListMutation(document.body, [insertedFrame]),
      attributeMutation(updatedFrame),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [record],
        mountedHost: false,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
  })

  test('rescans dynamically associated labels', () => {
    const input = document.createElement('input')
    input.id = 'login-email'
    document.body.append(input)
    const label = document.createElement('label')
    label.htmlFor = 'login-email'

    for (const record of [
      childListMutation(document.body, [label]),
      attributeMutation(label),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [record],
        mountedHost: false,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
  })

  test('rescans text changes in externally referenced labels', () => {
    document.body.innerHTML = `
      <span id="action-label">Continue</span>
      <button aria-labelledby="action-label"></button>
    `
    const label = document.querySelector('#action-label')
    const labelText = label?.firstChild
    if (!(labelText instanceof Text)) throw new Error('expected label text')
    labelText.data = 'Use passkey'
    const request: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [
        new TestMutationRecord({
          type: 'characterData',
          target: labelText,
        }),
      ],
      mountedHost: false,
      renderedWorkflow: false,
    }

    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request)
        .shouldScheduleScan,
    ).toBe(true)
  })

  test('rescans dynamically inserted email-verification checkpoints', () => {
    const checkpoint = document.createElement('div')
    checkpoint.textContent = 'Please verify your email before continuing.'
    document.body.append(checkpoint)
    const request: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [childListMutation(document.body, [checkpoint])],
      mountedHost: false,
      renderedWorkflow: false,
    }

    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request)
        .shouldScheduleScan,
    ).toBe(true)
  })

  test('rescans dynamically inserted instruction roles', () => {
    const heading = document.createElement('h2')
    heading.textContent = 'Recovery codes'
    const listItem = document.createElement('li')
    listItem.textContent = 'A1B2-C3D4-E5F6'
    const code = document.createElement('code')
    code.textContent = 'ABCD-EFGH-IJK1'
    const paragraph = document.createElement('legend')
    const paragraphText = document.createTextNode('Backup codes')
    paragraph.append(paragraphText)
    document.body.append(heading, listItem, code, paragraph)

    for (const record of [
      childListMutation(document.body, [heading, listItem, code]),
      new TestMutationRecord({
        type: 'characterData',
        target: paragraphText,
      }),
    ]) {
      const request: Parameters<
        typeof authenticationSurfaceObservation.authenticationMutationImpact
      >[0] = {
        records: [record],
        mountedHost: false,
        renderedWorkflow: false,
      }
      expect(
        authenticationSurfaceObservation.authenticationMutationImpact(request)
          .shouldScheduleScan,
      ).toBe(true)
    }
  })

  test('rescans admitted instruction text changes even when prior copy was unrelated', () => {
    for (const tag of ['h2', 'label', 'legend']) {
      const instruction = document.createElement(tag)
      const copy = document.createTextNode('Account details')
      instruction.append(copy)
      document.body.append(instruction)
      copy.data = 'Save your recovery codes'
      for (const record of [
        childListMutation(instruction, [copy]),
        new TestMutationRecord({ type: 'characterData', target: copy }),
      ]) {
        const request: Parameters<
          typeof authenticationSurfaceObservation.authenticationMutationImpact
        >[0] = {
          records: [record],
          mountedHost: false,
          renderedWorkflow: false,
        }
        expect(
          authenticationSurfaceObservation.authenticationMutationImpact(request)
            .shouldScheduleScan,
        ).toBe(true)
      }
      instruction.remove()
    }
  })

  test('rescans when the last backup-code evidence disappears', () => {
    const heading = document.createElement('h2')
    heading.textContent = 'Backup codes'
    const instructions = document.createElement('p')
    instructions.textContent = 'Save these recovery codes somewhere secure.'
    const code = document.createElement('code')
    code.textContent = 'A1B2-C3D4-E5F6'
    document.body.append(heading, instructions, code)
    heading.remove()
    instructions.remove()
    code.remove()
    const request: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [
        childListMutation(document.body, [], [heading, instructions, code]),
      ],
      mountedHost: false,
      renderedWorkflow: false,
    }

    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(request)
        .shouldScheduleScan,
    ).toBe(true)

    document.body.append(heading, instructions, code)
    heading.hidden = true
    instructions.hidden = true
    code.hidden = true
    const hiddenRequest: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [attributeMutation(heading)],
      mountedHost: false,
      renderedWorkflow: false,
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(
        hiddenRequest,
      ).shouldScheduleScan,
    ).toBe(true)

    heading.hidden = false
    instructions.hidden = false
    code.hidden = false
    const headingText = heading.firstChild
    if (!(headingText instanceof Text)) {
      throw new Error('expected recovery heading text')
    }
    headingText.data = 'Account details'
    instructions.textContent = 'Your account is ready.'
    code.textContent = '12:01'
    const textRequest: Parameters<
      typeof authenticationSurfaceObservation.authenticationMutationImpact
    >[0] = {
      records: [
        new TestMutationRecord({
          type: 'characterData',
          target: headingText,
        }),
      ],
      mountedHost: false,
      renderedWorkflow: false,
    }
    expect(
      authenticationSurfaceObservation.authenticationMutationImpact(textRequest)
        .shouldScheduleScan,
    ).toBe(true)
  })
})
