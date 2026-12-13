import { expect, test } from 'vitest'
import landing from '../../../index.html?raw'
import landingViews from '../../../src/landing/generated-views.json'

test('the inventory advertises one primitive per localized button', () => {
  const page = new DOMParser().parseFromString(landing, 'text/html')
  const term = '#cryptography button.crypto-term'
  const terms = page.querySelectorAll(term)
  const heading = page.querySelector(
    '#cryptography .inventory-heading .eyebrow',
  )

  expect(terms).toHaveLength(16)
  expect(heading?.textContent).toContain(`/ ${terms.length} `)
  for (const view of Object.values(landingViews)) {
    const details = view.targets.filter(
      (target) => target.attribute === 'data-i18n-detail',
    )
    expect(details).toHaveLength(terms.length)
    for (const detail of details) {
      expect(page.querySelectorAll(term + detail.selector)).toHaveLength(1)
    }
  }
})
