import { describe, expect, test } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import KeyringUtilities from '$lib/components/KeyringUtilities.svelte'
import { KeyringUtilitiesLayout } from '$lib/components/keyring-utilities-layout'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function renderUtilities(layout: KeyringUtilitiesLayout) {
  const vault = VaultStateTestFixture.create()
  return render(KeyringUtilities, { vault, layout })
}

/** The logs link opens the log viewer in a new tab, after data clearing. */
function expectTrailingLogsLink(view: ReturnType<typeof renderUtilities>) {
  const logs = view.getByTestId('keyring-app-logs')
  expect(logs.getAttribute('href')).toBe('/logs')
  expect(logs.getAttribute('target')).toBe('_blank')
  expect(logs.getAttribute('rel')).toBe('noopener')
  const cleanup = view.getByTestId('delete-local-vault-confirm')
  expect(
    cleanup.compareDocumentPosition(logs) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy()
}

describe('keyring utilities', () => {
  test('list app logs last, under the cells that lead', () => {
    const view = renderUtilities(KeyringUtilitiesLayout.Inline)

    expect(
      view
        .getByTestId('keyring-utilities')
        .contains(view.getByTestId('keyring-app-logs')),
    ).toBe(false)
    expectTrailingLogsLink(view)
  })

  test('end the options menu with app logs', async () => {
    const view = renderUtilities(KeyringUtilitiesLayout.Corner)

    await fireEvent.click(view.getByTestId('keyring-more-options'))

    expectTrailingLogsLink(view)
  })
})
