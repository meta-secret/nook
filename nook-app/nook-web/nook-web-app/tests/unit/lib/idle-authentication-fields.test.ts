import assert from 'node:assert/strict'
import { afterEach, expect, test, vi } from 'vitest'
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
  vi.restoreAllMocks()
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

test('field dependencies sleep until an editable input appears and retire after removal', () => {
  start('<main></main>')
  const owner = new IdleAuthenticationFields(document)
  owner.reconcile()
  const changed = vi.spyOn(owner, 'changed')
  const article = document.createElement('article')
  article.innerHTML = '<h2>Media</h2><button>Play</button><input type="range">'
  document.body.append(article)
  expect(owner.observe(observer.takeRecords())).toBe(false)
  expect(changed).not.toHaveBeenCalled()
  const field = article.querySelector('input')
  if (!field) throw new Error('Expected media slider')
  field.type = 'password'
  expect(owner.observe(observer.takeRecords())).toBe(true)
  owner.reconcile()
  article.remove()
  expect(owner.observe(observer.takeRecords())).toBe(true)
  owner.reconcile()
  changed.mockClear()
  document.body.append(document.createElement('span'))
  expect(owner.observe(observer.takeRecords())).toBe(false)
  expect(changed).not.toHaveBeenCalled()
  document.body.insertAdjacentHTML(
    'beforeend',
    '<form><input autocomplete="one-time-code"></form>',
  )
  expect(owner.observe(observer.takeRecords())).toBe(true)
})

test('nested and repeated additions search only one current subtree alongside search', () => {
  start('<form><input type="search"></form><main></main>')
  const main = document.querySelector('main')
  assert(main)
  const owner = new IdleAuthenticationFields(document)
  const wrapper = document.createElement('section')
  main.append(wrapper)
  for (let index = 0; index < 50; index++) {
    const article = document.createElement('article')
    wrapper.append(article)
    const button = document.createElement('button')
    article.append(button)
    button.append('Reply')
  }
  const records = observer.takeRecords()
  const queries = vi.spyOn(Element.prototype, 'querySelectorAll')
  const single = vi.spyOn(Element.prototype, 'querySelector')
  expect(owner.observe(records)).toBe(false)
  expect(queries).toHaveBeenCalledTimes(1)
  expect(single).not.toHaveBeenCalled()

  for (let index = 0; index < 50; index++) {
    wrapper.remove()
    main.append(wrapper)
  }
  queries.mockClear()
  expect(owner.observe(observer.takeRecords())).toBe(false)
  // One control search shared by addition and removal, plus external form links.
  expect(queries).toHaveBeenCalledTimes(2)
  expect(single).not.toHaveBeenCalled()
})

test('a moved submitter still wakes a previous owner when nested in another removed root', () => {
  start(
    '<form><input type="password"><button>Next</button></form><main></main><footer></footer>',
  )
  const owner = new IdleAuthenticationFields(document)
  const button = document.querySelector('button')
  const main = document.querySelector('main')
  const footer = document.querySelector('footer')
  assert(button && main && footer)
  button.remove()
  footer.append(button)
  button.remove()
  main.append(button)
  main.remove()
  expect(owner.observe(observer.takeRecords())).toBe(true)
  footer.append(main)
  expect(owner.observe(observer.takeRecords())).toBe(false)
})

test('repeated moves into a form and external form links observe current ownership', () => {
  start(
    '<form id="login"><input autocomplete="one-time-code"></form><main><button>Continue</button></main>',
  )
  const owner = new IdleAuthenticationFields(document)
  const button = document.querySelector('button')
  const form = document.querySelector('form')
  const main = document.querySelector('main')
  assert(button && form && main)
  button.remove()
  form.append(button)
  expect(owner.observe(observer.takeRecords())).toBe(true)

  button.remove()
  main.append(button)
  expect(owner.observe(observer.takeRecords())).toBe(true)
  button.textContent = 'Reply'
  expect(owner.observe(observer.takeRecords())).toBe(false)
  button.setAttribute('form', 'login')
  button.textContent = 'Next'
  expect(owner.observe(observer.takeRecords())).toBe(true)
  main.remove()
  expect(owner.observe(observer.takeRecords())).toBe(true)
})

test('a changed input owner, label text and visibility survive simultaneous target edits', () => {
  start(
    '<form id="first"></form><form id="second"></form><section hidden><input id="otp" form="first" autocomplete="one-time-code"></section><label for="otp"><span>Value</span></label>',
  )
  const owner = new IdleAuthenticationFields(document)
  const otp = document.querySelector('input')
  const label = document.querySelector('span')
  const section = document.querySelector('section')
  assert(otp && label && section)
  otp.setAttribute('id', 'otp')
  otp.setAttribute('form', 'second')
  expect(owner.observe(observer.takeRecords())).toBe(true)
  label.textContent = 'Code'
  label.textContent = 'Verification code'
  expect(owner.observe(observer.takeRecords())).toBe(true)
  section.append('Visible')
  section.removeAttribute('hidden')
  expect(owner.observe(observer.takeRecords())).toBe(true)
})

test('dormant discovery skips detached additions but inspects reattached nested OTP fields', () => {
  start('<main></main>')
  const owner = new IdleAuthenticationFields(document)
  owner.reconcile()
  const section = document.createElement('section')
  document.body.append(section)
  const form = document.createElement('form')
  section.append(form)
  form.insertAdjacentHTML('beforeend', '<input autocomplete="one-time-code">')
  section.remove()
  expect(owner.observe(observer.takeRecords())).toBe(false)

  document.body.append(section)
  form.remove()
  section.append(form)
  const query = vi.spyOn(section, 'querySelector')
  const nested = vi.spyOn(form, 'querySelector')
  expect(owner.observe(observer.takeRecords())).toBe(true)
  expect(query).toHaveBeenCalledTimes(1)
  expect(nested).not.toHaveBeenCalled()
})
