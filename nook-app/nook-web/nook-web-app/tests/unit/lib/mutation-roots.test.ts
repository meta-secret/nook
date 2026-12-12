import { afterEach, expect, test } from 'vitest'
import { outermostElements } from '../../../../nook-web-extension/src/content/autofill/mutation-roots'

afterEach(() => {
  document.body.replaceChildren()
})

test('overlapping search roots share a walk in connected and detached trees', () => {
  const section = document.createElement('section')
  const middle = document.createElement('article')
  const left = document.createElement('button')
  const right = document.createElement('span')
  const detached = document.createElement('form')
  const password = document.createElement('input')
  document.body.append(section)
  section.append(middle)
  middle.append(left, right)
  detached.append(password)
  const nodes = new Set<Element>([
    left,
    detached,
    right,
    section,
    password,
    left,
  ])
  expect([...outermostElements(nodes)]).toEqual([detached, section])
  expect(nodes.size).toBe(5)

  section.remove()
  document.body.append(right, detached)
  expect([...outermostElements(nodes)]).toEqual([detached, right, section])
  document.body.append(left, password)
  expect([...outermostElements(nodes)]).toEqual([...nodes])
})

test('separate siblings sharing ancestors remain independent search roots', () => {
  const parent = document.createElement('div')
  const nodes = new Set<Element>()
  for (let index = 0; index < 50; index++) {
    const article = document.createElement('article')
    article.append(document.createElement('span'))
    parent.append(article)
    nodes.add(article)
  }
  expect([...outermostElements(nodes)]).toEqual([...nodes])
  nodes.add(parent)
  expect([...outermostElements(nodes)]).toEqual([parent])
})
