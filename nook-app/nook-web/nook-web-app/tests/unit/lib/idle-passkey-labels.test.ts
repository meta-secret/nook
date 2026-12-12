import assert from 'node:assert/strict'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { IdlePasskeyLabels } from '../../../../nook-web-extension/src/content/autofill/idle-passkey-labels'

let index: IdlePasskeyLabels
let observer: MutationObserver

beforeEach(() => {
  index = new IdlePasskeyLabels('button')
  observer = new MutationObserver(() => {})
  const options: MutationObserverInit = {
    attributes: true,
    attributeOldValue: true,
    characterData: true,
    childList: true,
    subtree: true,
  }
  observer.observe(document.body, options)
})

afterEach(() => {
  observer.disconnect()
  document.body.replaceChildren()
  vi.restoreAllMocks()
})

function change(edit: () => void): Set<Element> {
  edit()
  const batch = observer.takeRecords()
  expect(batch.length).toBeGreaterThan(0)
  return index.synchronize(batch).controls
}

function element(selector: string): Element {
  const found = document.querySelector(selector)
  assert(found)
  return found
}

test('bootstraps once across repeated insertions, moves, retargets and removals', () => {
  document.body.innerHTML =
    '<span id="first"></span><span id="second"></span><main></main><footer></footer>'
  const first = element('#first')
  const second = element('#second')
  const main = element('main')
  const footer = element('footer')
  const query = vi.spyOn(document, 'querySelectorAll')
  expect(change(() => first.append('Play'))).toEqual(new Set())
  for (let i = 0; i < 24; i++) {
    const row = document.createElement('section')
    const button = document.createElement('button')
    button.setAttribute('aria-labelledby', 'first second')
    row.append(button)
    change(() => main.append(row))
    expect(change(() => first.append('a'))).toEqual(new Set([button]))
    change(() => {
      button.setAttribute('aria-labelledby', 'second')
      footer.append(row)
    })
    expect(change(() => first.append('b'))).toEqual(new Set())
    expect(change(() => second.append('c'))).toEqual(new Set([button]))
    change(() => row.remove())
    expect(change(() => second.append('d'))).toEqual(new Set())
  }
  expect(query).toHaveBeenCalledTimes(1)
})

test('recognizes both ID endpoints and nested labels added or removed with a subtree', () => {
  document.body.innerHTML =
    '<button aria-labelledby="before"></button><a href="#" aria-labelledby="after"></a><main></main>'
  const before = element('button')
  const after = element('a')
  const main = element('main')
  observer.takeRecords()
  const wrap = document.createElement('span')
  const label = document.createElement('span')
  label.id = 'before'
  wrap.append(label)
  expect(change(() => main.append(wrap))).toEqual(new Set([before]))
  expect(
    change(() => {
      label.id = 'after'
    }),
  ).toEqual(new Set([before, after]))
  expect(change(() => label.append('forward'))).toEqual(new Set([after]))
  expect(change(() => wrap.remove())).toEqual(new Set([after]))
})

test('an empty lazy index shares the inserted subtree walk and skips detached rows', () => {
  document.body.innerHTML = '<main id="feed"></main>'
  const feed = element('main')
  const initial = vi.spyOn(document, 'querySelectorAll')
  change(() => feed.append('First'))
  expect(initial).toHaveBeenCalledOnce()
  const row = document.createElement('article')
  row.innerHTML = '<button>Play</button><span>Duration</span>'
  const subtree = vi.spyOn(row, 'querySelectorAll')
  change(() => feed.append(row))
  expect(subtree).toHaveBeenCalledOnce()
  change(() => row.remove())
  expect(subtree).toHaveBeenCalledOnce()
  expect(initial).toHaveBeenCalledOnce()
})

test('repeated edits inspect the shared label ancestry just once per delivery', () => {
  document.body.innerHTML =
    '<button aria-labelledby="subject"></button><section id="subject"><b></b><i></i></section>'
  const control = element('button')
  const root = element('section')
  const first = element('b')
  const second = element('i')
  observer.takeRecords()
  const read = vi.spyOn(root, 'id', 'get')
  expect(
    change(() => {
      for (let i = 0; i < 50; i++) {
        first.append('A')
        second.append('B')
      }
    }),
  ).toEqual(new Set([control]))
  expect(read).toHaveBeenCalledOnce()
  expect(change(() => second.append('C'))).toEqual(new Set([control]))
  expect(read).toHaveBeenCalledTimes(2)
})

test('nested insertion and repeated moves search only the final outer subtree', () => {
  document.body.innerHTML =
    '<button aria-labelledby="action"></button><main></main><aside></aside>'
  const control = element('button')
  const first = element('main')
  const second = element('aside')
  const group = document.createElement('section')
  const child = document.createElement('article')
  const label = document.createElement('span')
  label.id = 'action'
  observer.takeRecords()
  const nested = vi.spyOn(child, 'querySelectorAll')
  expect(
    change(() => {
      first.append(group)
      group.append(child)
      child.append(label)
    }),
  ).toEqual(new Set([control]))
  expect(nested).not.toHaveBeenCalled()
  const outer = vi.spyOn(group, 'querySelectorAll')
  expect(
    change(() => {
      for (let i = 0; i < 25; i++) {
        second.append(group)
        first.append(group)
      }
      group.remove()
    }),
  ).toEqual(new Set([control]))
  expect(
    outer.mock.calls.filter(([selector]) => selector === '[id]'),
  ).toHaveLength(1)
  expect(change(() => first.append(group))).toEqual(new Set([control]))
})

test('an ID reassigned after detachment keeps every previous endpoint', () => {
  document.body.innerHTML =
    '<button aria-labelledby="old"></button><button aria-labelledby="middle"></button><section><span id="old"></span></section>'
  const old = element('button:first-of-type')
  const middle = element('button:last-of-type')
  const group = element('section')
  const label = element('span')
  observer.takeRecords()
  expect(
    change(() => {
      label.id = 'middle'
      label.id = 'final'
      group.remove()
    }),
  ).toEqual(new Set([old, middle]))
})

test('evaluates eligibility from current href, input type, role and marker', () => {
  document.body.innerHTML = '<span id="label">Play</span>'
  const label = element('#label')
  change(() => label.append('a'))
  for (const [tag, attribute, value] of [
    ['a', 'href', '#'],
    ['input', 'type', 'submit'],
    ['span', 'role', 'button'],
    ['span', 'data-nook-passkey-control', ''],
  ] as const) {
    const control = document.createElement(tag)
    control.setAttribute('aria-labelledby', 'label')
    change(() => document.body.append(control))
    expect(change(() => label.append('b'))).toEqual(new Set())
    change(() => control.setAttribute(attribute, value))
    expect(change(() => label.append('c'))).toEqual(new Set([control]))
    change(() => control.removeAttribute(attribute))
    expect(change(() => label.append('d'))).toEqual(new Set())
    change(() => control.remove())
  }
})

test('uses final document membership and reference tokens throughout a delivery', () => {
  document.body.innerHTML =
    '<button aria-labelledby="a"></button><i id="a"></i><i id="b"></i>'
  const button = element('button')
  const first = element('#a')
  const second = element('#b')
  change(() => first.append('a'))
  expect(
    change(() => {
      second.append('b')
      button.setAttribute('aria-labelledby', 'b')
    }),
  ).toEqual(new Set([button]))
  expect(
    change(() => {
      first.append('c')
      button.setAttribute('aria-labelledby', 'a')
      button.removeAttribute('aria-labelledby')
    }),
  ).toEqual(new Set())
  change(() => button.setAttribute('aria-labelledby', 'a'))
  const other = document.implementation.createHTMLDocument()
  expect(
    change(() => {
      first.append('d')
      other.body.append(button)
    }),
  ).toEqual(new Set())
  button.setAttribute('aria-labelledby', 'b')
  change(() => document.body.append(button))
  expect(change(() => first.append('e'))).toEqual(new Set())
  expect(change(() => second.append('f'))).toEqual(new Set([button]))
})
