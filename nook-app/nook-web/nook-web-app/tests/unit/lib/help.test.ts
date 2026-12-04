import { describe, expect, test } from 'vitest'
import {
  I18N_KEYS,
  type I18nKey,
} from '../../../../nook-web-shared/src/generated/i18n-keys'
import {
  HelpArticleId,
  HelpGroupId,
  helpGroups,
  searchHelp,
  type HelpCatalogRequest,
  type HelpSearchRequest,
} from '$lib/content/help'

describe('help topics', () => {
  test.each([false, true])(
    'keeps every related topic within the selected app (Sentinel %s)',
    (sentinel) => {
      const request: HelpCatalogRequest = { translate: (key) => key, sentinel }
      const groups = helpGroups(request)
      expect(groups.map((group) => group.id)).toEqual(
        Object.values(HelpGroupId),
      )
      const articles = groups.flatMap((group) => group.articles)
      const ids = articles.map((article) => article.id)
      const excluded = sentinel
        ? [HelpArticleId.Create, HelpArticleId.Extension]
        : [HelpArticleId.Sentinel]
      expect(ids).toEqual(
        Object.values(HelpArticleId).filter((id) => !excluded.includes(id)),
      )
      const onboarding = sentinel
        ? HelpArticleId.Sentinel
        : HelpArticleId.Create
      expect(groups[0]?.articles[1]?.id).toBe(onboarding)
      expect(articles[0]?.related).toContain(onboarding)
      for (const article of articles) {
        expect(article.visual.id).toBe(article.id)
        expect(Object.values(article.visual.labels).length).toBeGreaterThan(0)
        expect(article.related.length).toBeGreaterThan(0)
        expect(article.related).not.toContain(article.id)
        for (const related of article.related) expect(ids).toContain(related)
        const prefix = `help.articles.${article.id.replaceAll('-', '_')}`
        expect(article.title).toBe(`${prefix}.title`)
        expect(article.intro).toBe(`${prefix}.intro`)
        expect(article.steps).toEqual([
          `${prefix}.step1`,
          `${prefix}.step2`,
          `${prefix}.step3`,
        ])
        expect(article.tip).toBe(`${prefix}.tip`)
      }
    },
  )
})

describe('local help search', () => {
  const copy: Partial<Record<I18nKey, string>> = {
    [I18N_KEYS.HelpVisualEnterWords]: 'Введите кодовое слово',
    [I18N_KEYS.HelpVisualManagerFile]: 'Recovery file',
    [I18N_KEYS.HelpVisualProton]: 'Armored data.pgp',
    [I18N_KEYS.ProtonPassImportSource]: 'Proton Pass',
    [I18N_KEYS.HelpGroupsDevices]: 'Устройства',
    [I18N_KEYS.HelpArticlesReceiveTitle]: 'Приглашение',
    [I18N_KEYS.HelpArticlesReceiveIntro]: 'Откройте ссылку',
    [I18N_KEYS.HelpArticlesReceiveStep2]: 'Введите четыре слова',
    [I18N_KEYS.HelpArticlesReceiveTip]: 'Узнайте пароль у отправителя',
    [I18N_KEYS.HelpArticlesInviteStep3]: 'Поделитесь паролем',
    [I18N_KEYS.HelpArticlesSyncTitle]: 'Синхронизация',
    [I18N_KEYS.HelpArticlesSyncIntro]: 'Учётная запись',
    [I18N_KEYS.HelpArticlesHowItWorksStep1]: 'Синхронизация и импорт',
    [I18N_KEYS.HelpArticlesImportTitle]: 'Импорт паролей',
    [I18N_KEYS.HelpArticlesSaveTitle]: 'Сохранение и импорт',
    [I18N_KEYS.HelpArticlesSaveStep1]: 'Sync and recovery',
    [I18N_KEYS.HelpArticlesRecoverTitle]: 'Keyring recovery',
  }
  const request: HelpCatalogRequest = {
    sentinel: false,
    translate: (key) => copy[key] || '',
  }
  const groups = helpGroups(request)

  function matches(query: string) {
    const search: HelpSearchRequest = { groups, query }
    return searchHelp(search).flatMap((group) =>
      group.articles.map((article) => article.id),
    )
  }

  test('matches words across localized titles, introductions, instructions and tips', () => {
    expect(matches('  ПРИГЛАШЕНИЕ  ссылку   СЛОВА отправителя ')).toEqual([
      HelpArticleId.Receive,
    ])
    expect(matches('устройства парол')).toEqual([
      HelpArticleId.Invite,
      HelpArticleId.Receive,
    ])
    expect(matches('учетная')).toEqual([HelpArticleId.Sync])
  })

  test('indexes the localized illustration, including source names and formats', () => {
    expect(matches('КОДОВОЕ ссылку')).toEqual([HelpArticleId.Receive])
    expect(matches('PROTON data.pgp')).toEqual([HelpArticleId.Export])
    expect(matches('armored')).toEqual([HelpArticleId.Export])
  })

  test('ranks the strongest title match first across groups and within the same group', () => {
    expect(matches('ИМПОРТ')).toEqual([
      HelpArticleId.Import,
      HelpArticleId.Save,
      HelpArticleId.HowItWorks,
    ])
    expect(matches('синхронизация')).toEqual([
      HelpArticleId.Sync,
      HelpArticleId.HowItWorks,
    ])
    expect(matches('recovery')).toEqual([
      HelpArticleId.Recover,
      HelpArticleId.Save,
      HelpArticleId.Import,
    ])
  })

  test('filters empty groups without mutating the table of contents', () => {
    const search: HelpSearchRequest = { groups, query: 'четыре' }
    expect(searchHelp(search).map((group) => group.id)).toEqual([
      HelpGroupId.Devices,
    ])
    expect(matches('приглашение запись')).toEqual([])
    expect(matches('receive')).toEqual([])
    const cleared: HelpSearchRequest = { groups, query: '  ' }
    expect(searchHelp(cleared)).toBe(groups)
    expect(groups).toHaveLength(4)
  })
})
