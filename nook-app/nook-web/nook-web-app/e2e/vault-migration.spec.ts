import { createAuthenticator } from './helpers/native-passkey'
import {
  countCommittedGenerationLocators,
  HistoricalStore,
  type HistoricalRow,
  openHistoricalStorage,
  readHistoricalRow,
} from './helpers/historical-storage'
import {
  catalogTest,
  createHistoricalSimpleVault,
} from './helpers/historical-simple-release'
import { VaultWorkspace } from './helpers/vault-workspace'
import { expect, test } from './fixtures'
import {
  createLocalVaultOnLogin,
  disableLoginAutoUnlock,
  listLocalVaultEntries,
  readLocalVaultYamlFromIdb,
  revealSecretValue,
  saveApiKeyInVault,
  storeIdOfVaultYaml,
  unlockVaultOnLogin,
  waitForVaultAppMount,
  waitForVaultInitialized,
} from './helpers'

test('opens Simple storage only after explicit migration and retains the historical rows', async ({
  page,
}, testInfo) => {
  const row: HistoricalRow = {
    store: HistoricalStore.Vault,
    key: 'vault_registry',
    value: '{"vaults":[]}',
  }
  await openHistoricalStorage(page, row)
  if (testInfo.project.name !== 'simple-isolation') {
    await waitForVaultAppMount(page)
    await expect(page.getByTestId('vault-migration-gate')).toHaveCount(0)
    const databases = await page.evaluate(() => indexedDB.databases())
    expect(databases.map(({ name }) => name)).not.toContain(
      'nook_simple_generation_2',
    )
    const locatorCount = await countCommittedGenerationLocators(page)
    expect(locatorCount).toBe(0)
    return
  }
  test.slow()
  const gate = page.getByTestId('vault-migration-gate')
  await expect(gate).toBeVisible({ timeout: 75_000 })
  await expect(gate.getByRole('link')).toHaveAttribute('href', '/releases/')
  await expect(page.getByTestId('app-shell-content')).toHaveCount(0)
  await testInfo.attach('upgrade-desktop', {
    body: await gate.screenshot(),
    contentType: 'image/png',
  })
  await gate.getByRole('button', { name: 'Not now' }).press('Enter')
  await expect(gate.getByRole('status')).toContainText('Upgrade postponed')
  expect(await countCommittedGenerationLocators(page)).toBe(0)
  expect(await readHistoricalRow(page, row)).toBe(row.value)
  await expect(page.getByTestId('app-shell-content')).toHaveCount(0)
  await page.route('**/releases/index.json', (route) =>
    route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }),
  )
  await page.reload()
  await expect(gate).toBeVisible({ timeout: 75_000 })
  await expect(gate).toContainText('The release archive could not be reached')
  await expect(gate.getByRole('link')).toHaveAttribute('href', '/releases/')
  await gate.getByRole('button', { name: 'Create upgraded copy' }).click()
  await waitForVaultAppMount(page)
  expect(await countCommittedGenerationLocators(page)).toBe(1)
  await expect(gate).toHaveCount(0)
  // The upgraded generation can hold a fresh protected keyring without
  // changing the retained vault registry.
  await createLocalVaultOnLogin(page, 'Upgraded Simple vault')
  const label = 'Created after upgrade'
  const value = 'fixture-only-after-upgrade'
  await saveApiKeyInVault(page, label, value)
  // Saving starts after the next paint. Navigation must follow the committed
  // row, even when the click returns while the vault still reports idle.
  await expect(page.getByTestId('add-secret-panel')).toBeHidden()
  expect(await revealSecretValue(page, label)).toBe(value)
  // The retained registry is empty. Only the upgraded copy has a vault.
  const active = storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))
  const [entry] = await listLocalVaultEntries(page)
  expect(entry?.store_id).toBe(active)
  await disableLoginAutoUnlock(page)
  await page.reload()
  await unlockVaultOnLogin(page)
  expect(await revealSecretValue(page, label)).toBe(value)
  expect(storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))).toBe(active)
  const retained = await readHistoricalRow(page, row)
  expect(retained).toBe(row.value)
  await page.goto('/releases/')
  await page.getByTestId('check-device-formats').click()
  await expect(
    page.getByRole('radio', { name: /Upgraded format/ }),
  ).toBeChecked()
  await expect(page.getByTestId('release-vault-schema')).toHaveText('2.0.0')
  await expect(page.getByTestId('release-keyring-schema')).toHaveText('2.0.0')
  await page.getByRole('radio', { name: /Original format/ }).check()
  await expect(page.getByTestId('release-vault-schema')).toHaveText(
    'No local vault found',
  )
  await expect(page.getByTestId('release-keyring-schema')).toHaveText(
    'No local keyring found',
  )
})

test('keeps pending provider edits in the earlier Simple release', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple storage')
  const pending: HistoricalRow = {
    store: HistoricalStore.Outbox,
    key: 'outbox_index:local',
    value: '["event"]',
  }
  await openHistoricalStorage(page, pending)
  const gate = page.getByTestId('vault-migration-gate')
  await expect(gate).toBeVisible({ timeout: 75_000 })
  await expect(gate).toContainText('finish syncing pending changes')
  await expect(gate.getByRole('button')).toHaveCount(0)
  await expect(gate.getByRole('link')).toHaveAttribute('href', '/releases/')
})

for (const sample of [
  {
    name: 'vault only',
    store: HistoricalStore.Vault,
    key: 'vault:local',
    value: 'fixture',
    vault: '1.0.0',
    keyring: 'No local keyring found',
  },
  {
    name: 'obsolete numeric keyring envelope',
    store: HistoricalStore.Vault,
    key: 'local_identity_keyring_v1',
    value: '{"version":1,"entries":[]}',
    vault: 'No local vault found',
    keyring: 'Keyring found, version unreadable',
  },
  {
    name: 'current keyring only',
    store: HistoricalStore.Vault,
    key: 'local_identity_keyring_v1',
    value: '{"version":"V2","data":{"entries":[]}}',
    vault: 'No local vault found',
    keyring: '2.0.0',
  },
  {
    name: 'unknown keyring envelope',
    store: HistoricalStore.Vault,
    key: 'local_identity_keyring_v1',
    value: '{"version":7,"entries":[]}',
    vault: 'No local vault found',
    keyring: 'Keyring found, version unreadable',
  },
  {
    name: 'keyring history without an envelope',
    store: HistoricalStore.Events,
    key: 'identity_event:fixture',
    value: 'fixture',
    vault: 'No local vault found',
    keyring: 'Keyring history found, no local envelope',
  },
  {
    name: 'unreadable keyring envelope',
    store: HistoricalStore.Vault,
    key: 'local_identity_keyring_v1',
    value: '{}',
    vault: 'No local vault found',
    keyring: 'Keyring found, version unreadable',
  },
]) {
  test(
    'reports independent local storage versions for ' + sample.name,
    async ({ page }, testInfo) => {
      test.skip(
        testInfo.project.name !== 'simple-isolation',
        'Public Simple release chooser',
      )
      await openHistoricalStorage(
        page,
        { store: sample.store, key: sample.key, value: sample.value },
        '/releases/',
      )
      await page.getByTestId('check-device-formats').click()
      await expect(page.getByTestId('release-vault-schema')).toHaveText(
        sample.vault,
      )
      await expect(page.getByTestId('release-keyring-schema')).toHaveText(
        sample.keyring,
      )
    },
  )
}

catalogTest(
  'upgrades the archived Simple passkey vault and keeps the original readable',
  async ({ page, baseURL }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name === 'sentinel-isolation',
      'Simple vault baseline',
    )
    const isolated = testInfo.project.name === 'simple-isolation'
    catalogTest.slow()
    const old = new URL('/simple/', baseURL)
    old.hostname = 'localhost'
    const latest = new URL('/', old.origin)
    const authenticator = await createAuthenticator(page)
    await page.goto(old.href)
    await createHistoricalSimpleVault(page)
    expect(authenticator.registrations()).toBe(1)
    const label = 'Before upgrade'
    const originalValue = 'fixture-only-before-upgrade'
    await saveApiKeyInVault(page, label, originalValue)
    expect(await revealSecretValue(page, label)).toBe(originalValue)
    await disableLoginAutoUnlock(page)
    await page.goto(latest.href)
    if (isolated) {
      const gate = page.getByTestId('vault-migration-gate')
      await expect(gate).toBeVisible({ timeout: 75_000 })
      await expect(gate.getByTestId('matching-reader')).toHaveAttribute(
        'href',
        '/simple/',
      )
      await expect(gate.getByTestId('migration-reader')).toHaveCount(0)
      await expect(page.getByTestId('app-shell-content')).toHaveCount(0)
      expect(await countCommittedGenerationLocators(page)).toBe(0)
    } else {
      await waitForVaultAppMount(page)
      await waitForVaultInitialized(page)
      expect(
        await page.evaluate(() => window.__nookVault?.errorMsg),
      ).toBeTruthy()
      expect(
        await page.evaluate(() => window.__nookVault?.deviceProtectionReady),
      ).toBe(false)
      await expect(page.getByTestId('vault-panel')).toHaveCount(0)
    }
    await page.goto(new URL('/releases/', old.origin).href)
    const originalReader = page.getByRole('link', {
      name: 'Open in Nook v3.0.1',
    })
    const archiveReader = page.getByRole('link', {
      name: 'Open Nook v3.0.1',
      exact: true,
    })
    await expect(originalReader).toHaveCount(0)
    await expect(archiveReader).toHaveAttribute('href', '/simple/')
    await page.getByRole('button', { name: 'Check this device' }).click()
    await expect(page.getByTestId('release-vault-schema')).toHaveText('1.0.0')
    await expect(page.getByTestId('release-keyring-schema')).toHaveText('1.0.0')
    await expect(originalReader).toHaveAttribute('href', '/simple/')
    const chooser = page.getByTestId('simple-releases')
    const language = chooser.getByTestId('header-language-select')
    await language.click()
    await chooser.getByRole('option', { name: 'Русский' }).click()
    await expect(chooser.getByTestId('matching-reader')).toHaveAccessibleName(
      'Открыть в Nook v3.0.1',
    )
    const review = chooser.getByTestId('migration-reader')
    if (isolated) {
      await expect(review).toHaveAccessibleName(
        'Проверить возможность переноса в этом приложении',
      )
    }
    await language.click()
    await chooser.getByRole('option', { name: 'English' }).click()
    const originalRow = page
      .locator('#release-index')
      .getByRole('listitem')
      .filter({ hasText: 'v3.0.1' })
    await expect(originalRow.getByText('Format match')).toBeVisible()
    await expect(originalRow.locator('.format-fact').first()).toContainText(
      'Vault 1.0.0',
    )
    await expect(originalRow.locator('.format-fact')).toHaveCount(2)
    await expect(originalRow).not.toContainText('→')
    await page.getByRole('button', { name: 'Clear results' }).click()
    await expect(archiveReader).toHaveAttribute('href', '/simple/')
    if (isolated) {
      await expect(review).toHaveCount(0)
      await page.getByTestId('check-device-formats').click()
      await expect(review).toHaveAccessibleName('Review migration in this app')
      await expect(review).toHaveAttribute('href', '/')
      await review.press('Enter')
      await expect(page).toHaveURL(latest.href)
      await expect(page.getByTestId('vault-migration-gate')).toBeVisible()
      expect(await countCommittedGenerationLocators(page)).toBe(0)
      await page.getByRole('button', { name: 'Create upgraded copy' }).click()
      await waitForVaultAppMount(page)
      await unlockVaultOnLogin(page)
      expect(await revealSecretValue(page, label)).toBe(originalValue)
      expect(await countCommittedGenerationLocators(page)).toBe(1)
      await disableLoginAutoUnlock(page)
      await page.reload()
      await waitForVaultAppMount(page)
      await unlockVaultOnLogin(page)
      expect(await revealSecretValue(page, label)).toBe(originalValue)
      await disableLoginAutoUnlock(page)
      await page.goto(new URL('/releases/', old.origin).href)
    }
    await archiveReader.click()
    await expect(page).toHaveURL(old.href)
    await unlockVaultOnLogin(page, { workspace: VaultWorkspace.simpleV301 })
    expect(await revealSecretValue(page, label)).toBe(originalValue)
    const { credentials } = await authenticator.session.send(
      'WebAuthn.getCredentials',
      { authenticatorId: authenticator.authenticatorId },
    )
    expect(credentials).toHaveLength(1)
    expect(credentials[0]?.rpId).toBe('localhost')
    expect(authenticator.registrations()).toBe(1)
  },
)

catalogTest(
  'inspects local storage only on request and keeps an empty device empty',
  async ({ page, context }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Public Simple release chooser',
    )
    await page.addInitScript(() => {
      const factory = IDBFactory.prototype
      const list = factory.databases
      const open = factory.open
      const remove = factory.deleteDatabase
      factory.databases = function () {
        performance.mark('compatibility-list')
        return list.call(this)
      }
      factory.open = function (...args) {
        performance.mark('compatibility-open')
        return open.apply(this, args)
      }
      factory.deleteDatabase = function (...args) {
        performance.mark('compatibility-delete')
        return remove.apply(this, args)
      }
    })
    await page.goto('/releases/')
    const check = page.getByRole('button', { name: 'Check this device' })
    await expect(check).toBeVisible()
    await expect(
      page.locator('#release-index').getByRole('listitem').first(),
    ).toBeVisible()
    const observedOperations = () =>
      page.evaluate(() =>
        performance
          .getEntriesByType('mark')
          .map((entry) => entry.name)
          .filter((name) => name.startsWith('compatibility-')),
      )
    await expect(page.getByTestId('release-vault-schema')).toHaveText(
      'Not checked',
    )
    await expect(page.getByTestId('release-keyring-schema')).toHaveText(
      'Not checked',
    )
    expect(await observedOperations()).toEqual([])
    await context.setOffline(true)
    try {
      await check.press('Enter')
      await expect(page.getByTestId('device-format-result')).toContainText(
        'No local vault or keyring data was found for this site.',
      )
      await expect(page.getByTestId('release-vault-schema')).toHaveText(
        'No local vault found',
      )
      await expect(page.getByTestId('release-keyring-schema')).toHaveText(
        'No local keyring found',
      )
      const operations = await observedOperations()
      expect(operations).toContain('compatibility-list')
      expect(operations).not.toContain('compatibility-open')
      expect(operations).not.toContain('compatibility-delete')
      expect(await page.evaluate(() => indexedDB.databases())).toHaveLength(0)
    } finally {
      await context.setOffline(false)
    }
  },
)

catalogTest(
  'keeps the release diagram fixed when checking local versions in both languages',
  async ({ page }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Public release chooser',
    )
    for (const view of [
      {
        width: 320,
        path: '/releases/ru',
        title: 'Как Nook открывает сейф',
        savedVault: 'Ваш сейф',
        copyOutcomes: ['Без изменений', 'Обновлённая копия'],
        outcomes: ['Не читает формат', 'Читает формат'],
        examples: [
          'Если новая версия Nook поддерживает формат вашего сейфа, она откроет его без изменений.',
          'Если новая версия Nook не читает формат сейфа, откройте его в проверенной совместимой версии.',
          'Если обновление поддерживается и вы его подтвердите, Nook обновит отдельную копию. Сохранённый сейф останется без изменений.',
        ],
        localTitle: 'Локальное хранилище и связка ключей',
        emptyVault: 'Локальное хранилище не найдено',
      },
      {
        width: 430,
        path: '/releases/',
        title: 'How Nook opens a vault',
        savedVault: 'Your saved vault',
        copyOutcomes: ['Kept as is', 'Upgraded copy'],
        outcomes: ['Can’t read this format', 'Reads this format'],
        examples: [
          'If the latest Nook supports your vault’s format, it can open your saved vault as is.',
          'If the latest Nook can’t read your vault’s format, use an older release verified to read it.',
          'If you confirm a supported upgrade, Nook upgrades a separate copy and leaves your saved vault as is.',
        ],
        localTitle: 'Local vault and keyring',
        emptyVault: 'No local vault found',
      },
    ]) {
      await page.setViewportSize({ width: view.width, height: 844 })
      await page.goto(view.path)
      const guide = page.getByRole('region', { name: view.title })
      const choices = guide.getByRole('radio')
      await expect(choices).toHaveCount(3)
      await choices.first().focus()
      for (const [index, summary] of view.examples.entries()) {
        if (index) await page.keyboard.press('ArrowRight')
        await expect(choices.nth(index)).toBeChecked()
        const drawing = guide.getByRole('img', { name: summary })
        await expect(drawing).toBeVisible()
        await expect(
          drawing.getByText(view.savedVault, { exact: true }),
        ).toBeVisible()
        if (index === 2) {
          for (const outcome of view.copyOutcomes) {
            await expect(
              drawing.getByText(outcome, { exact: true }),
            ).toBeVisible()
          }
        }
        if (index < 2) {
          const readers = drawing.getByTestId('example-reader')
          const vault = drawing.getByTestId('example-vault')
          await expect(readers).toHaveCount(index + 1)
          await expect(vault).toHaveCount(1)
          if (index === 1) {
            for (const outcome of view.outcomes) {
              await expect(
                drawing.getByText(outcome, { exact: true }),
              ).toBeVisible()
            }
          }
          const vaultLeft = await vault.evaluate(
            (el) => el.getBoundingClientRect().left,
          )
          for (const reader of await readers.all()) {
            expect(
              await reader.evaluate((el) => el.getBoundingClientRect().right),
            ).toBeLessThan(vaultLeft)
          }
        }
        const caption = guide.getByText(summary, { exact: true })
        await expect(caption).toBeVisible()
        const controls = await guide.getByRole('group').boundingBox()
        const explanation = await caption.boundingBox()
        const diagram = await drawing.boundingBox()
        if (!controls || !explanation || !diagram)
          throw new Error('Missing example layout')
        expect(controls.y + controls.height).toBeLessThanOrEqual(explanation.y)
        expect(explanation.y + explanation.height).toBeLessThanOrEqual(
          diagram.y,
        )
      }
      const guideBefore = await guide.innerHTML()
      const local = page.getByRole('region', { name: view.localTitle })
      const check = local.getByTestId('check-device-formats')
      await expect(page.getByTestId('check-device-formats')).toHaveCount(1)
      await check.focus()
      const scrollBefore = await page.evaluate(() => window.scrollY)
      await check.press('Enter')
      await expect(local.getByTestId('release-vault-schema')).toHaveText(
        view.emptyVault,
      )
      const vaultValue = local.getByTestId('release-vault-schema')
      const keyringValue = local.getByTestId('release-keyring-schema')
      const vaultBox = await vaultValue.boundingBox()
      const keyringBox = await keyringValue.boundingBox()
      if (!vaultBox || !keyringBox)
        throw new Error('Missing local format tiles')
      expect(vaultBox.y).toBe(keyringBox.y)
      expect(vaultBox.x + vaultBox.width).toBeLessThan(keyringBox.x)
      await expect(check).toBeFocused()
      expect(await guide.innerHTML()).toBe(guideBefore)
      expect(await page.evaluate(() => window.scrollY)).toBe(scrollBefore)
      await expect(page.locator('main > section').first()).toHaveAccessibleName(
        view.title,
      )
      const appVersion = page.getByTestId('release-running-build')
      const appSchema = page.getByTestId('release-running-schema')
      await expect(appVersion).toBeVisible()
      await expect(appSchema).toBeVisible()
      const keyringSchema = page.getByTestId('release-running-keyring-schema')
      await expect(keyringSchema).toBeVisible()
      await expect(keyringSchema).toHaveText('2.0.0')
      const schemas = page.locator('dl[aria-labelledby="writer-schemas"]')
      await expect(schemas.locator('dt')).toHaveCount(2)
      await expect(schemas.getByTestId('release-running-schema')).toHaveText(
        '2.0.0',
      )
      const top = (element: Element) => element.getBoundingClientRect().top
      expect(await appSchema.evaluate(top)).toBe(
        await keyringSchema.evaluate(top),
      )
      const metadata = page.locator(
        'section[aria-labelledby="running-build"] details',
      )
      await expect(metadata).not.toHaveAttribute('open')
      await metadata.locator('summary').press('Enter')
      await expect(metadata.locator('dl')).toBeVisible()
      await metadata.locator('summary').press('Enter')
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBe(view.width)
    }
  },
)

catalogTest(
  'offers v3.0.1 before setup and excludes it after checking a new Simple keyring',
  async ({ page, baseURL }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Simple release navigation',
    )
    const latest = new URL('/', baseURL)
    latest.hostname = 'localhost'
    await page.goto(latest.href)
    const releases = page.getByTestId('dashboard-nook-versions')
    const panel = page.getByTestId('first-vault-start')
    const header = page.locator('.app-header:visible')
    const left = await panel.evaluate(
      (element) => element.getBoundingClientRect().left,
    )
    const right = await panel.evaluate(
      (element) => element.getBoundingClientRect().right,
    )
    await expect
      .poll(() =>
        header
          .locator('.app-header-inner > :first-child')
          .evaluate((element) => element.getBoundingClientRect().left),
      )
      .toBe(left)
    await expect
      .poll(() =>
        header
          .locator('.app-header-tools')
          .evaluate((element) => element.getBoundingClientRect().right),
      )
      .toBe(right)
    const source = header.getByRole('link', {
      name: 'Nook is open source on GitHub',
    })
    await expect(source).toHaveText('')
    await expect(source).toHaveAttribute(
      'href',
      'https://github.com/meta-secret/nook',
    )
    await source.focus()
    await expect(source).toBeFocused()
    const sourceTarget = await source.boundingBox()
    expect(sourceTarget?.width).toBeGreaterThanOrEqual(44)
    expect(sourceTarget?.height).toBeGreaterThanOrEqual(44)
    const more = page.getByTestId('keyring-more-options')
    await more.click()
    await expect(releases).toBeVisible()
    await releases.click()
    await expect(
      page.getByRole('heading', { name: 'Choose a version', exact: true }),
    ).toBeVisible()
    const baseline = page.getByRole('link', {
      name: 'Open Nook v3.0.1',
      exact: true,
    })
    await expect(baseline).toHaveAttribute('href', '/simple/')
    await baseline.click()
    await expect(page).toHaveURL(new URL('/simple/', latest.origin).href)
    await waitForVaultAppMount(page)
    const metadata = await page.evaluate(async () => {
      const response = await fetch('/simple/release.json')
      const document: unknown = await response.json()
      return document
    })
    expect(metadata).toMatchObject({
      version: '3.0.1',
      tag: 'v3.0.1',
      commit: '26cd6aac9ffdca3125ac17f1d8fd23314e7588d5',
    })
    await page.goto(latest.href)
    await createAuthenticator(page)
    await createLocalVaultOnLogin(page, 'Release navigation vault')
    await page.getByTestId('header-keyrings-btn').click()
    await page.getByTestId('keyring-switcher').click()
    // A shown keyring lists its utilities inline, without the ⋯ menu.
    const location = page.url()
    const documentStart = await page.evaluate(() => performance.timeOrigin)
    await releases.click()
    await expect(baseline).toHaveAttribute('href', '/simple/')
    await page.getByTestId('check-device-formats').click()
    await expect(page.getByTestId('release-vault-schema')).toHaveText('2.0.0')
    await expect(page.getByTestId('release-keyring-schema')).toHaveText('2.0.0')
    await expect(page.locator('#release-index')).toContainText(
      'This release cannot open the selected local copy.',
    )
    await expect(baseline).toHaveCount(0)
    await expect(page.locator('a[href="/simple/"]')).toHaveCount(0)
    await page.getByRole('button', { name: 'Back to Nook' }).click()
    await expect(page).toHaveURL(location)
    expect(await page.evaluate(() => performance.timeOrigin)).toBe(
      documentStart,
    )
    await expect(page.getByTestId('header-lock-vault-btn')).toBeVisible()
    await page.getByTestId('header-language-select').click()
    await page.getByTestId('header-language-option-ru').click()
    const localized = releases
    await expect(localized).toBeVisible()
    await page.getByTestId('header-lock-vault-btn').click()
    await expect(page.getByTestId('login-gate')).toBeVisible()
    await page.getByTestId('keyring-switcher').click()
    await localized.click()
    await expect(
      page.getByRole('heading', { name: 'Выбор версии', exact: true }),
    ).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Открыть Nook v3.0.1', exact: true }),
    ).toHaveAttribute('href', '/simple/')
    await page.reload()
    await expect(
      page.getByRole('heading', { name: 'Выбор версии', exact: true }),
    ).toBeVisible()
  },
)

catalogTest(
  'keeps a direct release chooser public and distinguishes a preview from its matching commit',
  async ({ page }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Simple public release chooser',
    )
    const commit = '26cd6aac9ffdca3125ac17f1d8fd23314e7588d5'
    await page.route('**/releases/', async (route) => {
      const document = await route.fetch()
      const stamp = JSON.stringify({
        channel: 'preview',
        preview: 'pr-1867',
        baseTag: 'v3.2.0-rc.1+vendor',
        commit,
      })
      const body = (await document.text())
        .replace(
          /<script type="application\/json" id="nook-release-build">[^<]*<\/script>/,
          '',
        )
        .replace(
          '</head>',
          '<script type="application/json" id="nook-release-build">' +
            stamp +
            '</script></head>',
        )
      await route.fulfill({ response: document, body })
    })
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({
        json: {
          releases: [
            { tag: 'v3.0.1', path: '/simple/', commit },
            {
              tag: 'v3.1.0',
              path: '/releases/v3.1.0/',
              commit: '1'.repeat(40),
            },
          ],
        },
      }),
    )
    await page.goto('/releases/')
    const versions = page.locator('section[aria-labelledby="running-build"]')
    await expect(versions).toHaveAccessibleName('Running app')
    const local = page.getByRole('region', {
      name: 'Local vault and keyring',
    })
    await expect(versions.getByTestId('release-running-build')).toHaveText(
      '3.2.0-rc.1+vendor',
    )
    await expect(versions.getByTestId('release-running-schema')).toHaveText(
      '2.0.0',
    )
    await expect(versions.getByTestId('release-running-schema')).toBeVisible()
    await expect(versions.locator('details')).not.toHaveAttribute('open')
    await expect(
      versions.getByTestId('release-running-keyring-schema'),
    ).toBeVisible()
    await expect(
      versions.getByTestId('release-running-keyring-schema'),
    ).toHaveText('2.0.0')
    await expect(versions.getByRole('button')).toHaveCount(0)
    await expect(
      local.getByRole('button', { name: 'Check this device' }),
    ).toBeVisible()
    await expect(local.getByTestId('release-vault-schema')).toHaveText(
      'Not checked',
    )
    await expect(
      page.getByRole('link', { name: 'Open Nook v3.0.1' }),
    ).toBeVisible()
    await expect(
      page.locator('#release-index').getByRole('listitem').first(),
    ).toContainText('v3.1.0')
    await expect(
      page.locator('#release-index').getByRole('listitem').first(),
    ).toContainText('Latest')
    await expect(
      page.getByRole('link', { name: 'Open Nook v3.1.0' }),
    ).toHaveAttribute('href', '/releases/v3.1.0/')
    await expect(page.getByText('Currently running')).toHaveCount(0)
    const runningSource = page.locator(
      'section[aria-labelledby="running-build"] details',
    )
    const buildVersion = runningSource.getByText(
      '3.2.0-rc.1+vendor.git.26cd6aac9ffd',
      { exact: true },
    )
    await expect(buildVersion).toBeHidden()
    await runningSource.locator('summary').focus()
    await page.keyboard.press('Enter')
    await expect(buildVersion).toBeVisible()
    await expect(
      runningSource.getByText('Git commit', { exact: true }),
    ).toBeVisible()
    await expect(runningSource.locator('code').last()).toHaveText(commit)
    await expect(runningSource.locator('code').last()).toBeVisible()
    await expect(runningSource).toContainText('simple-browser-keyring-v2')
    await expect(runningSource.locator('#writer-schemas')).toHaveCount(0)
    await expect(
      versions.getByText('Preview build', { exact: true }),
    ).toHaveCount(1)
    await expect(versions).not.toContainText('release_catalog.')
    const languages = page.getByTestId('header-language-select')
    await languages.click()
    await page.getByRole('option', { name: 'Русский' }).click()
    await expect(
      versions.getByText('Предварительная сборка', { exact: true }),
    ).toHaveCount(1)
    await expect(
      page.getByRole('region', { name: 'Запущенное приложение' }),
    ).toContainText('Схемы записи')
    await expect(versions).not.toContainText('release_catalog.')
    await languages.click()
    await page.getByRole('option', { name: 'English' }).click()
    await runningSource.locator('summary').focus()
    await page.keyboard.press('Space')
    await expect(runningSource.locator('code').last()).toBeHidden()
    const rowSource = page
      .locator('#release-index')
      .getByRole('listitem')
      .first()
      .locator('details')
    await rowSource.locator('summary').click()
    await expect(rowSource.locator('code').last()).toHaveText('1'.repeat(40))
    await expect(rowSource.locator('code').last()).toBeVisible()
    expect(await page.evaluate(() => indexedDB.databases())).toHaveLength(0)
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({ status: 503 }),
    )
    await page.reload()
    await expect(
      page.getByText('The release list could not be loaded.'),
    ).toBeVisible()
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({ json: { releases: [] } }),
    )
    await page.getByRole('button', { name: 'Try again' }).click()
    await expect(
      page.getByText('No releases have been published on this site.'),
    ).toBeVisible()
  },
)

catalogTest(
  'shows format milestones first and finds any exact version in a long archive',
  async ({ page }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Simple release catalog',
    )
    const historical = {
      tag: 'v3.0.1',
      path: '/simple/',
      commit: '26cd6aac9ffdca3125ac17f1d8fd23314e7588d5',
      vaultFormatLineage: ['baseline'],
      releasedAt: '2026-12-05T22:25:32Z',
    }
    const release = (
      tag: string,
      days: number,
      vaultFormatLineage: string[],
    ) => ({
      tag,
      path: '/releases/' + tag + '/',
      commit: days.toString(16).padStart(40, '0'),
      vaultFormatLineage,
      releasedAt: new Date(Date.UTC(2027, 0, days)).toISOString(),
    })
    const baseline = ['baseline']
    const next = ['baseline', 'isolated']
    const releases = [
      historical,
      release('v3.0.2', 1, baseline),
      release('v3.1.0-rc.1', 2, next),
      ...Array.from({ length: 100 }, (_, patch) =>
        release('v3.1.' + patch, 3 + patch, next),
      ),
    ]
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({ json: { releases } }),
    )
    await page.goto('/releases/')
    const rows = page.locator('#release-index').getByRole('listitem')
    await expect(rows).toHaveCount(3)
    await expect(rows.nth(0)).toContainText('v3.1.99')
    await expect(rows.nth(1)).toContainText('v3.1.0')
    await expect(rows.nth(1).getByRole('link')).toHaveAccessibleDescription(
      /Original format → Upgraded format/,
    )
    const original = rows.nth(2)
    await expect(original).toContainText('Original Simple release')
    const language = page.getByTestId('header-language-select')
    await language.click()
    await page.getByRole('option', { name: 'Русский' }).click()
    await expect(
      page.getByRole('button', { name: 'Все версии (103)' }),
    ).toBeVisible()
    await expect(original.getByRole('link')).toHaveAccessibleName(
      'Открыть Nook v3.0.1',
    )
    await expect(original.locator('summary')).toHaveAccessibleName(
      'v3.0.1 · Git-коммит',
    )
    await language.click()
    await page.getByRole('option', { name: 'English' }).click()
    const source = original.locator('details')
    await source.locator('summary').press('Enter')
    await expect(source.locator('code')).toHaveText(historical.commit)
    await expect(original.getByRole('link')).toHaveAttribute('href', '/simple/')
    await source.locator('summary').press('Space')
    await expect(source.locator('code')).toBeHidden()
    await page
      .getByRole('button', { name: 'All versions (103)' })
      .press('Enter')
    await expect(rows).toHaveCount(30)
    await page.getByRole('button', { name: 'Show more versions' }).click()
    await expect(rows).toHaveCount(60)
    const search = page.getByRole('searchbox', { name: 'Search by version' })
    await search.fill('V3.1.0-RC')
    await expect(rows).toHaveCount(1)
    await expect(rows.getByRole('link')).toHaveAttribute(
      'href',
      '/releases/v3.1.0-rc.1/',
    )
    await expect(rows.first()).not.toContainText(
      'Introduced a vault storage upgrade',
    )
    await search.fill('v123.0.0')
    await expect(page.getByRole('status')).toHaveText(
      'No versions match your search.',
    )
    await page.getByRole('button', { name: 'Release highlights' }).click()
    await expect(rows).toHaveCount(3)
    await expect(search).toHaveCount(0)
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({ json: { releases: [historical] } }),
    )
    await page.reload()
    await expect(
      page.locator('#release-index').getByRole('listitem'),
    ).toHaveCount(1)
    await expect(
      page.getByRole('button', { name: /All versions/ }),
    ).toHaveCount(0)
  },
)

catalogTest(
  'loads the current release chooser from a pinned prerelease and keeps it current on reload',
  async ({ page, baseURL }, testInfo) => {
    catalogTest.skip(
      testInfo.project.name !== 'simple-isolation',
      'Pinned Simple release',
    )
    const tag = 'v3.2.0-rc--1+linux--arm'
    const mount = '/releases/' + tag
    const commit = '1'.repeat(40)
    await page.route('**/releases/index.json', (route) =>
      route.fulfill({
        json: { releases: [{ tag, path: mount + '/', commit }] },
      }),
    )
    // Serve the actual app binary at a synthetic future mount; deep pages share its asset base.
    await page.route(
      (url) => url.pathname.startsWith(mount + '/'),
      async (route) => {
        const request = route.request()
        const url = new URL(request.url())
        const isDocument = request.resourceType() === 'document'
        url.pathname = isDocument ? '/' : url.pathname.slice(mount.length)
        const response = await route.fetch({ url: url.href })
        if (!isDocument) {
          await route.fulfill({ response })
          return
        }
        const stamp = JSON.stringify({ version: tag.slice(1), tag, commit })
        const shell = (await response.text())
          .replace(
            /<script type="application\/json" id="nook-release-build">[^<]*<\/script>/,
            '',
          )
          .replace('<head>', '<head><base href="' + mount + '/">')
          .replace(
            '</head>',
            '<script type="application/json" id="nook-release-build">' +
              stamp +
              '</script></head>',
          )
        await route.fulfill({ response, body: shell })
      },
    )
    await page.goto(mount + '/')
    const archivedStart = await page.evaluate(() => performance.timeOrigin)
    const entry = page.getByTestId('dashboard-nook-versions')
    await page.getByTestId('keyring-more-options').click()
    await expect(entry).toHaveAccessibleName('Nook versions ' + tag)
    await expect(entry).toHaveAttribute('href', '/releases/')
    await entry.click()
    await expect(page).toHaveURL(new URL('/releases/', baseURL).href)
    await expect(page.getByTestId('release-running-build')).not.toHaveText(
      tag.slice(1),
    )
    await expect(page.getByText('Currently running')).toHaveCount(0)
    expect(await page.evaluate(() => performance.timeOrigin)).not.toBe(
      archivedStart,
    )
    const archivedLink = page.getByRole('link', { name: 'Open Nook ' + tag })
    await expect(archivedLink).toHaveAttribute('href', mount + '/')
    const chooser = page.getByTestId('simple-releases')
    const language = chooser.getByTestId('header-language-select')
    const english = chooser.getByRole('option', { name: 'English' })
    const russian = chooser.getByRole('option', { name: 'Русский' })
    await expect(language).toHaveText('EN')
    await language.press('Enter')
    await expect(english).toHaveAttribute('aria-selected', 'true')
    await expect(english).toBeFocused()
    await english.press('ArrowDown')
    await expect(russian).toBeFocused()
    await russian.press('Escape')
    await expect(language).toBeFocused()
    await expect(chooser.getByRole('listbox')).toHaveCount(0)
    await language.click()
    await chooser.getByRole('heading', { name: 'Choose a version' }).click()
    await expect(chooser.getByRole('listbox')).toHaveCount(0)
    await language.press('ArrowDown')
    await english.press('End')
    await russian.press('Enter')
    await expect(page).toHaveURL(new URL('/releases/ru', baseURL).href)
    await expect(language).toBeFocused()
    await expect(language).toHaveText('RU')
    await page.reload()
    await expect(page.getByTestId('release-running-build')).not.toHaveText(
      tag.slice(1),
    )
    await language.click()
    await expect(russian).toHaveAttribute('aria-selected', 'true')
    await russian.press('Home')
    await english.press('Enter')
    await expect(page).toHaveURL(new URL('/releases/', baseURL).href)
    await page.getByRole('button', { name: 'Back to Nook' }).click()
    await page.getByTestId('keyring-more-options').click()
    await expect(page.getByTestId('dashboard-nook-versions')).toBeVisible()
    await expect(page).toHaveURL(new URL('/vault', baseURL).href)
  },
)
