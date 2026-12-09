import { describe, expect, test } from 'vitest'
import { preEngineText } from '../../../../nook-web-shared/src/pre-engine-text'
import landingViews from '../../../src/landing/generated-views.json'

describe('pre-engine localization', () => {
  test('landing respects the first supported browser language and the persisted choice', () => {
    expect(
      preEngineText.landingLocale({
        stored: '',
        languages: ['de', 'EN-gb', 'ru'],
      }),
    ).toBe('en')
    expect(
      preEngineText.landingLocale({ stored: 'ru', languages: ['en'] }),
    ).toBe('ru')
    expect(
      preEngineText.landingLocale({ stored: 'unknown', languages: ['ru-RU'] }),
    ).toBe('ru')
    expect(
      preEngineText.landingLocale({ stored: '', languages: ['de-DE'] }),
    ).toBe('en')
  })

  test('vault startup keeps its Russian browser preference until a supported choice is saved', () => {
    expect(
      preEngineText.startupLocale({
        stored: '',
        languages: ['en-US', 'ru-RU'],
      }),
    ).toBe('ru')
    expect(
      preEngineText.startupLocale({ stored: 'en', languages: ['ru'] }),
    ).toBe('en')
    expect(preEngineText.startupLocale({ stored: '', languages: [] })).toBe(
      'en',
    )
  })

  test('Rust interpolates the selected template and preserves literal replacement text', () => {
    expect(
      preEngineText.format({
        template: landingViews.ru.labels.ExtensionInstallStatus,
        values: { version: '2.0', channel: '🚀 {version}' },
      }),
    ).toBe('Канал: 🚀 {version} · Версия: 2.0')
    expect(
      preEngineText.format({
        template: landingViews.en.labels.GithubStarsAccessible,
        values: { count: '1,024' },
      }),
    ).toBe('View Nook on GitHub · GitHub stars: 1,024')
  })
})
