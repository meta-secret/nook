import { expect, test } from '@playwright/test'
import {
  createLocalVaultOnLogin,
  disableLoginAutoUnlock,
  revealSecretValue,
  saveApiKeyInVault,
  unlockVaultOnLogin,
  waitForVaultAppMount,
} from './helpers'
import {
  countCommittedGenerationLocators,
  HistoricalStore,
  openHistoricalStorage,
  readHistoricalRow,
  writeHistoricalRow,
  type HistoricalRow,
} from './helpers/historical-storage'
import { createAuthenticator } from './helpers/native-passkey'
import { catalogTest } from './helpers/historical-simple-release'

test('upgrades a current passkey keyring stored in the baseline layout', async ({
  page,
  baseURL,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple storage')
  test.slow()
  const latest = new URL('/', baseURL)
  latest.hostname = 'localhost'
  const authenticator = await createAuthenticator(page)
  // Keep the relying party and IndexedDB origin fixed across the build change.
  const requests = latest.origin + '/**'
  await page.route(requests, async (route) => {
    const url = new URL(route.request().url())
    url.hostname = '127.0.0.1'
    url.port = '5176'
    const response = await route.fetch({ url: url.href })
    await route.fulfill({ response })
  })
  await page.goto(latest.href)
  await createLocalVaultOnLogin(page, 'Baseline passkey vault')
  const label = 'Before the storage upgrade'
  const value = 'fixture-only-before-upgrade'
  await saveApiKeyInVault(page, label, value)
  await expect(page.getByTestId('add-secret-panel')).toBeHidden()
  expect(await revealSecretValue(page, label)).toBe(value)
  await disableLoginAutoUnlock(page)
  await page.unroute(requests)
  await page.goto(latest.href)
  const gate = page.getByTestId('vault-migration-gate')
  await expect(gate).toBeVisible({ timeout: 75_000 })
  expect(await countCommittedGenerationLocators(page)).toBe(0)
  await gate.getByRole('button', { name: 'Create upgraded copy' }).click()
  await waitForVaultAppMount(page)
  await unlockVaultOnLogin(page)
  expect(await revealSecretValue(page, label)).toBe(value)
  expect(await countCommittedGenerationLocators(page)).toBe(1)
  expect(authenticator.registrations()).toBe(1)
})

test('leaves the original untouched if a pending edit arrives before consent', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple storage')
  const source: HistoricalRow = {
    store: HistoricalStore.Vault,
    key: 'vault_registry',
    value: '{"vaults":[]}',
  }
  await page.setViewportSize({ width: 320, height: 780 })
  await page.emulateMedia({ colorScheme: 'dark' })
  await openHistoricalStorage(page, source)
  const gate = page.getByTestId('vault-migration-gate')
  await expect(gate).toBeVisible({ timeout: 75_000 })
  expect(await gate.evaluate((element) => element.scrollWidth)).toBe(320)
  await testInfo.attach('upgrade-phone-dark', {
    body: await gate.screenshot(),
    contentType: 'image/png',
  })
  const pending: HistoricalRow = {
    store: HistoricalStore.Outbox,
    key: 'outbox_index:local',
    value: '["event"]',
  }
  await writeHistoricalRow(page, pending)
  await gate.getByRole('button', { name: 'Create upgraded copy' }).click()
  await expect(gate.getByRole('alert')).toContainText(
    'Nook could not finish the upgrade',
  )
  expect(await countCommittedGenerationLocators(page)).toBe(0)
  expect(await readHistoricalRow(page, source)).toBe(source.value)
  await page.reload()
  await expect(gate).toContainText('finish syncing pending changes')
  await expect(gate.getByRole('button')).toHaveCount(0)
})

test('blocks startup and preserves an unsupported keyring', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple storage')
  const source: HistoricalRow = {
    store: HistoricalStore.Vault,
    key: 'local_identity_keyring_v1',
    value: '{"version":7,"entries":[]}',
  }
  await openHistoricalStorage(page, source)
  const shell = page.getByTestId('vault-startup-shell')
  await expect(shell).toHaveAttribute('data-state', 'unavailable', {
    timeout: 75_000,
  })
  await expect(shell.getByRole('alert')).toContainText(
    'Nook could not check the format of this browser’s vault storage.',
  )
  await expect(page.getByTestId('app-shell-content')).toHaveCount(0)
  await expect(page.getByTestId('vault-migration-gate')).toHaveCount(0)
  await expect(shell).toContainText('No verified reader found for this copy.')
  await expect(shell.getByTestId('matching-reader')).toHaveCount(0)
  await expect(shell.getByTestId('migration-reader')).toHaveCount(0)
  await expect(shell.getByRole('button', { name: 'Check again' })).toBeVisible()
  expect(await countCommittedGenerationLocators(page)).toBe(0)
  expect(await readHistoricalRow(page, source)).toBe(source.value)
})

catalogTest(
  'keeps the reader but withholds migration while only the outbox index shows pending changes',
  async ({ page }) => {
    catalogTest.skip(
      catalogTest.info().project.name !== 'simple-isolation',
      'Simple release chooser',
    )
    const vault: HistoricalRow = {
      store: HistoricalStore.Vault,
      key: 'vault:local',
      value: 'fixture',
    }
    const pending: HistoricalRow = {
      store: HistoricalStore.Outbox,
      key: 'outbox_index:local',
      value: '["event"]',
    }
    const empty: HistoricalRow = { ...pending, value: '[]' }
    await page.goto('/releases/ru')
    await writeHistoricalRow(page, vault)
    await writeHistoricalRow(page, pending)
    const check = page.getByTestId('check-device-formats')
    const reader = page.getByTestId('matching-reader')
    const review = page.getByTestId('migration-reader')
    await check.click()
    await expect(reader).toHaveAttribute('href', '/simple/')
    await expect(review).toHaveCount(0)
    expect(await readHistoricalRow(page, pending)).toBe(pending.value)
    await writeHistoricalRow(page, empty)
    await check.click()
    await expect(review).toHaveAccessibleName(
      'Проверить возможность переноса в этом приложении',
    )
    await expect(review).toHaveAttribute('href', '/')
    await expect(reader).toHaveAttribute('href', '/simple/')
    expect(await readHistoricalRow(page, empty)).toBe(empty.value)
    expect(await countCommittedGenerationLocators(page)).toBe(0)
  },
)

catalogTest(
  'offers a format match without admitting a malformed vault at startup',
  async ({ page }) => {
    const info = catalogTest.info()
    catalogTest.skip(info.project.name !== 'simple-isolation', 'Simple storage')
    const source: HistoricalRow = {
      store: HistoricalStore.Vault,
      key: 'vault:local',
      value: 'invalid-vault-document',
    }
    const phone = { width: 320, height: 780 }
    await page.setViewportSize(phone)
    await page.goto('/releases/')
    await writeHistoricalRow(page, source)
    await page.goto('/')
    const shell = page.getByTestId('vault-startup-shell')
    const reader = shell.getByTestId('matching-reader')
    const start = { timeout: 75_000 }
    await expect(reader).toHaveAccessibleName('Open in Nook v3.0.1', start)
    await expect(reader).toHaveAttribute('href', '/simple/')
    await expect(shell.getByRole('alert')).toContainText(
      'Nook could not check the format',
    )
    await expect(shell.getByTestId('migration-reader')).toHaveCount(0)
    await expect(page.getByTestId('vault-migration-gate')).toHaveCount(0)
    expect(await shell.evaluate((element) => element.scrollWidth)).toBe(
      phone.width,
    )
    const evidence = {
      body: await shell.screenshot(),
      contentType: 'image/png',
    }
    await info.attach('format-recovery-phone', evidence)
    await page.evaluate(() => localStorage.setItem('nook_locale', 'ru'))
    const retry = { name: 'Check again' }
    await shell.getByRole('button', retry).press('Enter')
    await expect(reader).toHaveAccessibleName('Открыть в Nook v3.0.1', start)
    await expect(reader).toHaveAttribute('href', '/simple/')
    expect(await countCommittedGenerationLocators(page)).toBe(0)
    expect(await readHistoricalRow(page, source)).toBe(source.value)
  },
)
