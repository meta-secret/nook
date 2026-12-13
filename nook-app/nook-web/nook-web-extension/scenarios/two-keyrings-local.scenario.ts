import { expect, test, type Page } from '@playwright/test'
import {
  createFirstLocalVault,
  openKeyringsPage,
  openStoreId,
} from '../../nook-web-app/e2e/helpers'
import { firstPage } from './dev-browser'
import {
  protectWithPasskey,
  runScenario,
  saveLogin,
  startVaultWithPasskey,
} from './steps'

function keyringCard(page: Page, name: string) {
  return page.getByRole('article', { name })
}

/** Switch to a keyring on this browser and unlock it with its passkey. */
async function useKeyring(page: Page, name: string): Promise<void> {
  await openKeyringsPage(page)
  const card = keyringCard(page, name)
  const switcher = page.getByTestId('keyring-switcher')
  await expect(page.getByTestId('keyring-card')).toHaveCount(1)
  await switcher.click()
  const choices = page.getByTestId('keyring-switch-option')
  await expect(choices).toHaveCount(2)
  const choice = choices.filter({ hasText: name })
  await expect(choice).toHaveAttribute('aria-pressed', 'false')
  await choice.click()
  await expect(switcher).toHaveAttribute('aria-expanded', 'false')
  await expect(page.getByTestId('keyring-card')).toHaveCount(1)
  await expect(card).toHaveAttribute('data-status', 'locked')
  await card.getByTestId('keyring-unlock').click()
  await expect(card).toHaveAttribute('data-status', 'unlocked')
}

/** Open a keyring's vault from its card: it opens, with no error. */
async function openVaultFromCard(
  page: Page,
  ...[name, storeId]: readonly [string, string]
): Promise<void> {
  const card = keyringCard(page, name)
  await card
    .locator(`[data-testid="keyring-vault-row"][data-store-id="${storeId}"]`)
    .click()
  const open = page.getByTestId('vault-panel-open')
  await expect(open.or(page.getByRole('alert')).first()).toBeVisible()
  await expect(page.getByRole('alert')).toHaveCount(0)
  await open.click()
  await expect(page.getByTestId('vault-panel')).toBeVisible()
  expect(await openStoreId(page)).toBe(storeId)
}

// One browser with two keyrings, each holding a vault, each protected with
// its own passkey. Switching between them and opening each one's vault
// from its card uses that keyring's own key: neither vault is refused.
test('two keyrings on one browser each open their own vault', async () => {
  await runScenario(async (devices) => {
    const browser = await devices.open('this-device')
    const page = await firstPage(browser)
    let firstStoreId = ''
    let tripStoreId = ''
    await devices.step('first keyring with a vault', async () => {
      await startVaultWithPasskey(browser)
      await createFirstLocalVault(page, 'First')
      await saveLogin(page)
      firstStoreId = await openStoreId(page)
    })
    await devices.step('second keyring with its own vault', async () => {
      await openKeyringsPage(page)
      await page.getByTestId('keyring-switcher').click()
      await page.getByTestId('keyring-new').click()
      await page.getByTestId('new-keyring-name-input').fill('Work')
      await page.getByTestId('new-keyring-continue').click()
      await protectWithPasskey(page)
      await expect(page.getByTestId('new-keyring-ready')).toBeVisible()
      await page.getByTestId('new-keyring-vault-input').fill('Trip')
      await page.getByTestId('new-keyring-create-vault').click()
      await expect.poll(() => openStoreId(page)).not.toBe(firstStoreId)
      tripStoreId = await openStoreId(page)
    })
    await devices.step(
      'back on the first keyring, its vault opens',
      async () => {
        await useKeyring(page, 'Personal')
        await openVaultFromCard(page, 'Personal', firstStoreId)
      },
    )
    await devices.step(
      'back on the second keyring, its vault opens',
      async () => {
        await useKeyring(page, 'Work')
        await openVaultFromCard(page, 'Work', tripStoreId)
      },
    )
  })
})
