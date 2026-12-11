import assert from 'node:assert/strict'
import { afterEach, expect, test } from 'vitest'
import {
  idleDiscoveryChanges,
  IdleAuthenticationFields,
} from '../../../../nook-web-extension/src/content/autofill/idle-authentication-fields'

const observer = new MutationObserver(() => {})
const discovery = new IdleAuthenticationFields(document)

function start(markup: string): void {
  document.body.innerHTML = markup
  const options: MutationObserverInit = {
    childList: true,
    subtree: true,
    attributes: true,
    attributeOldValue: true,
    characterData: true,
  }
  observer.observe(document.body, options)
}

afterEach(() => {
  observer.disconnect()
  document.body.replaceChildren()
})

test('player controls and appended comment actions stay idle alongside a search form', () => {
  start(
    '<form><input type="search"></form><section><input type="range"><button>Play</button></section><article></article>',
  )
  document.querySelector('button')?.setAttribute('aria-label', 'Pause')
  document.querySelector('section')?.setAttribute('class', 'playing')
  document.querySelector('input[type="range"]')?.setAttribute('value', '8')
  document
    .querySelector('article')
    ?.insertAdjacentHTML('beforeend', '<p>Comment</p><button>Reply</button>')
  expect(discovery.changed(observer.takeRecords())).toBe(false)
})

test('discovers a nested late form, external advance control, ancestor reveal and removal', () => {
  start('<main></main>')
  const host = document.createElement('div')
  host.innerHTML =
    '<form id="login" hidden="hidden"><input type="password"></form>'
  document.body.append(host)
  expect(discovery.changed(observer.takeRecords())).toBe(true)
  const form = host.querySelector('form')
  form?.removeAttribute('hidden')
  expect(discovery.changed(observer.takeRecords())).toBe(true)
  document
    .querySelector('main')
    ?.insertAdjacentHTML('beforeend', '<button form="login">Next</button>')
  expect(discovery.changed(observer.takeRecords())).toBe(true)
  host.remove()
  expect(discovery.changed(observer.takeRecords())).toBe(true)
})

test('removing an ambiguous internal or external submit wakes its form', () => {
  start(
    '<form id="login"><input type="password"><button>Next</button><button>Other</button></form><button form="login">Continue</button>',
  )
  document.querySelector('form button')?.remove()
  expect(discovery.changed(observer.takeRecords())).toBe(true)
  document.querySelector('button[form]')?.remove()
  expect(discovery.changed(observer.takeRecords())).toBe(true)
})

test('idle discovery ignores only equivalent one-for-one text replacements', () => {
  start('<button>Play</button>')
  const button = document.querySelector('button')
  assert(button)
  button.textContent = 'Play'
  // Happy DOM reports removal and addition separately. Chromium supplies both
  // lists in a single childList record for the same textContent assignment.
  const records = observer.takeRecords()
  const insertion = records.find((record) => record.addedNodes.length)
  assert(insertion)
  const removal = records.find((record) => record.removedNodes.length)
  assert(removal)
  const replacement: MutationRecord = {
    ...insertion,
    removedNodes: removal.removedNodes,
  }
  expect(idleDiscoveryChanges([replacement])).toHaveLength(0)

  const added = document.createDocumentFragment()
  added.append('Use a passkey')
  const changed: MutationRecord = {
    ...replacement,
    addedNodes: added.childNodes,
  }
  expect(idleDiscoveryChanges([changed])).toEqual([changed])

  added.replaceChildren('P', 'lay')
  expect(idleDiscoveryChanges([changed])).toEqual([changed])

  const span = document.createElement('span')
  span.textContent = 'Play'
  added.replaceChildren(span)
  expect(idleDiscoveryChanges([changed])).toEqual([changed])
})
