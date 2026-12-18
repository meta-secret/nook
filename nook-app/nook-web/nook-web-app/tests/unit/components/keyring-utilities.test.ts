import { describe, expect, test } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function renderUtilities(layout: KeyringUtilitiesLayout) {
  const vault = VaultStateTestFixture.create()
  vault.isInitializing = false
  return render(KeyringUtilities, { vault, layout })
}

function follows(request: { earlier: Element; later: Element }): boolean {
  return Boolean(
    request.earlier.compareDocumentPosition(request.later) &
    Node.DOCUMENT_POSITION_FOLLOWING,
  )
}

/** Logs shares the versions row and opens in a new tab; clearing this
 * browser's data stands alone after that row. */
function expectLayout(view: ReturnType<typeof renderUtilities>) {
  const row = view.getByTestId('keyring-utilities')
  const logs = view.getByTestId('keyring-app-logs')
  expect(row.contains(logs)).toBe(true)
  expect(logs.getAttribute('href')).toBe('/logs')
  expect(logs.getAttribute('target')).toBe('_blank')
  expect(logs.getAttribute('rel')).toBe('noopener')

  const cleanup = view.getByTestId('keyring-data-cleanup')
  expect(row.contains(cleanup)).toBe(false)
  expect(follows({ earlier: row, later: cleanup })).toBe(true)
  expect(cleanup.contains(view.getByTestId('delete-local-vault-button'))).toBe(
    true,
  )
}

describe('keyring utilities', () => {
  test('pair logs with versions and set data clearing apart', () => {
    expectLayout(renderUtilities(KeyringUtilitiesLayout.Inline))
  })

  test('keep the same layout in the options menu', async () => {
    const view = renderUtilities(KeyringUtilitiesLayout.Corner)

    await fireEvent.click(view.getByTestId('keyring-more-options'))

    expectLayout(view)
    await fireEvent.click(view.getByTestId('delete-local-vault-button'))
    expect(document.activeElement).toBe(
      view.getByTestId('delete-local-vault-cancel'),
    )
    await fireEvent.keyDown(document, { key: 'Escape' })
    await fireEvent.click(view.getByTestId('keyring-more-options'))
    expect(view.queryByTestId('delete-local-vault-confirmation')).toBeFalsy()
    expectLayout(view)
  })
})
