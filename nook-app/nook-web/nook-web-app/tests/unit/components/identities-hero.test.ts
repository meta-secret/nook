import { render, within } from '@testing-library/svelte'
import { expect, test } from 'vitest'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }
import IdentitiesHero from '$lib/components/identities/IdentitiesHero.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const totals = { identities: 1, keys: 2, vaults: 12, unlocked: 1 }

test.each([en, ru])(
  'keeps the localized heading accessible beside the device diagram and terminal totals',
  (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    const view = render(IdentitiesHero, { vault, totals })
    const title = locale.workspace.identities_title
    const hero = view.getByRole('region', { name: title })
    expect(
      within(hero).getByRole('heading', { name: title, level: 1 }).classList,
    ).toContain('sr-only')
    expect(hero.querySelector('.device-setup-layout')).toBeFalsy()
    const diagram = within(view.getByRole('figure'))
    const labels = locale.first_run.guide
    expect(diagram.getByText(labels.my_device)).toBeTruthy()
    expect(diagram.getByText(labels.my_cloud)).toBeTruthy()
    expect(diagram.getByText(labels.another_device)).toBeTruthy()
    expect(
      diagram.getByRole('img', { name: labels.encrypted_copy }),
    ).toBeTruthy()
    expect(
      diagram.getByRole('img', { name: labels.device_series }),
    ).toBeTruthy()
    expect(
      view.getByText(locale.workspace.identities_prompt_command),
    ).toBeTruthy()
    const counts = within(view.getByTestId('identities-stats'))
    expect(counts.getAllByRole('term').map((term) => term.textContent)).toEqual(
      [
        locale.workspace.stats_identities,
        locale.workspace.stats_keys,
        locale.workspace.stats_vaults,
        locale.workspace.stats_unlocked,
      ],
    )
    expect(
      counts.getAllByRole('definition').map((count) => count.textContent),
    ).toEqual(['01', '02', '12', '01'])
  },
)

test('shows large totals and a locked directory without implying a connected device', () => {
  const vault = VaultStateTestFixture.create()
  const locked = { ...totals, keys: 125, unlocked: 0 }
  const view = render(IdentitiesHero, { vault, totals: locked })
  const counts = within(view.getByTestId('identities-stats'))
  expect(counts.getByText('125')).toBeTruthy()
  expect(counts.getByText('00')).toBeTruthy()
  expect(within(view.getByRole('figure')).queryByRole('status')).toBeFalsy()
})

test('keeps the diagram when an empty keyring directory hides totals', () => {
  const vault = VaultStateTestFixture.create()
  const view = render(IdentitiesHero, { vault, totals, showStats: false })
  expect(view.getByRole('figure')).toBeTruthy()
  expect(view.queryByTestId('identities-stats')).toBeFalsy()
})
