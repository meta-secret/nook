import { fireEvent, render, within } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import en from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }
import ru from '../../../../../nook-platform/nook-app-common/locales/ru.json' with { type: 'json' }
import HelpVisual from '$lib/components/help/HelpVisual.svelte'
import { HelpArticleId, helpGroups } from '$lib/content/help'
import HelpPage from '$lib/components/HelpPage.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function openHelp(locale: typeof en | typeof ru) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  const onClose = vi.fn()
  return { ...render(HelpPage, { vault, onClose }), onClose, vault }
}

test.each([en, ru])(
  'shows one localized task, its related topics and legal links',
  async (locale) => {
    const view = openHelp(locale)
    const help = locale.help
    const first = help.articles.how_it_works
    expect(document.activeElement).toBe(
      view.getByRole('heading', { level: 1, name: help.title }),
    )
    const article = within(view.getByRole('article', { name: first.title }))
    expect(article.getAllByRole('listitem')).toHaveLength(3)
    expect(article.getByText(first.step1)).toBeTruthy()
    expect(article.getByRole('figure', { name: first.title })).toBe(
      article.getByTestId('help-visual'),
    )
    expect(article.getByTestId('help-device-diagram')).toBeTruthy()
    expect(view.container.querySelector('.device-setup-layout')).toBeFalsy()
    await fireEvent.click(article.getByTestId('help-related-sync'))
    expect(view.queryByTestId('help-device-diagram')).toBeFalsy()
    expect(view.getByRole('figure', { name: help.articles.sync.title })).toBe(
      view.getByTestId('help-visual'),
    )
    expect(view.getByRole('article').textContent).toContain(
      help.articles.sync.intro,
    )
    expect(
      view.getByTestId('help-navigation-sync').getAttribute('aria-current'),
    ).toBe('page')
    expect(document.activeElement).toBe(
      view.getByRole('heading', { level: 2, name: help.articles.sync.title }),
    )
    await fireEvent.click(view.getByTestId('help-navigation-privacy'))
    expect(
      view
        .getByRole('link', { name: locale.legal.privacy_policy })
        .getAttribute('href'),
    ).toMatch(/privacy\.html$/)
    expect(
      view
        .getByRole('link', { name: locale.legal.terms_of_service })
        .getAttribute('href'),
    ).toMatch(/terms\.html$/)
    await fireEvent.click(
      view.getByRole('button', { name: locale.common.back }),
    )
    expect(view.onClose).toHaveBeenCalledTimes(1)
  },
)

test.each([en, ru])(
  'shows the translated visual for each of the 18 topics across both editions',
  (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    const rendered = new Set<HelpArticleId>()
    for (const sentinel of [false, true]) {
      const groups = helpGroups({ sentinel, translate: (key) => vault.t(key) })
      for (const article of groups.flatMap((group) => group.articles)) {
        if (rendered.has(article.id)) continue
        const view = render(HelpVisual, { vault, article })
        const visual = view.getByTestId('help-visual')
        expect(view.getByRole('figure', { name: article.title })).toBe(visual)
        for (const label of Object.values(article.visual.labels)) {
          expect(visual.textContent, article.id).toContain(label)
        }
        if (article.visual.id === HelpArticleId.Export) {
          for (const row of article.visual.formats) {
            for (const source of row.sources)
              expect(visual.textContent).toContain(source)
            expect(visual.textContent).toContain(row.format)
          }
        }
        rendered.add(article.id)
        view.unmount()
      }
    }
    expect(rendered).toEqual(new Set(Object.values(HelpArticleId)))
  },
)

test('updates the visual and its search terms when the language changes', async () => {
  const view = openHelp(en)
  const input = view.getByRole('searchbox')
  await fireEvent.input(input, {
    target: { value: en.help.visual.separate_channels },
  })
  expect(view.getByTestId('help-visual').textContent).toContain(
    en.help.visual.separate_channels,
  )
  view.vault.translations = JSON.stringify(ru)
  await view.findByTestId('help-no-results')
  await fireEvent.input(input, {
    target: { value: ru.help.visual.separate_channels },
  })
  expect(
    view.getByRole('figure', { name: ru.help.articles.invite.title })
      .textContent,
  ).toContain(ru.help.visual.separate_channels)
})

test('searches local text without changing location, opens the result and clears the query', async () => {
  const view = openHelp(en)
  const input = view.getByRole('searchbox', { name: en.help.search })
  const originalUrl = window.location.href
  await fireEvent.input(input, {
    target: { value: en.help.articles.import.step2 },
  })
  expect(view.getByRole('article').textContent).toContain(
    en.help.articles.import.title,
  )
  const toggle = view.getByTestId('help-topic-toggle')
  await fireEvent.click(toggle)
  expect(toggle.getAttribute('aria-expanded')).toBe('true')
  await fireEvent.keyDown(input, { key: 'Enter' })
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(view.getByRole('heading', { level: 2 }))
  await fireEvent.click(view.getByTestId('help-search-clear'))
  expect(view.getByTestId('help-section-import')).toBeTruthy()
  expect(document.activeElement).toBe(input)
  await fireEvent.input(input, { target: { value: 'no-such-local-topic' } })
  expect(view.getByTestId('help-no-results')).toBeTruthy()
  expect(view.queryByRole('article')).toBeFalsy()
  await fireEvent.keyDown(input, { key: 'Escape' })
  expect(view.getByRole('article')).toBeTruthy()
  expect(document.activeElement).toBe(input)
  expect(window.location.href).toBe(originalUrl)
})

test('closes the phone topic list on Escape or selection and moves focus appropriately', async () => {
  const view = openHelp(en)
  const toggle = view.getByTestId('help-topic-toggle')
  const topic = view.getByTestId('help-navigation-join')
  await fireEvent.click(toggle)
  expect(toggle.getAttribute('aria-expanded')).toBe('true')
  await fireEvent.keyDown(topic, { key: 'Escape' })
  expect(document.activeElement).toBe(toggle)
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  await fireEvent.click(toggle)
  await fireEvent.click(topic)
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(
    view.getByRole('heading', { level: 2, name: en.help.articles.join.title }),
  )
})
