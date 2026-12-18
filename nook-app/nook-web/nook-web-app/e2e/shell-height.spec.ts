import type { VaultState } from '$lib/vault.svelte'
import { expect, test } from './fixtures'
import {
  addSecret,
  clearBrowserVault,
  connectLocalVault,
  UI_TIMEOUT_MS,
  openVaultPage,
  openManagePage,
  ManagePage,
} from './helpers'

test.describe('authenticated shell layout', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/app/')
    await clearBrowserVault(page)
    await page.reload()
    await connectLocalVault(page)
    await expect(page.getByTestId('authenticated-shell')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
  })

  test('returns to the same vault height after using dashboard imports', async ({
    page,
  }) => {
    const shell = page.getByTestId('authenticated-shell')

    await expect(page.getByTestId('vault-panel')).toBeVisible()
    const vaultHeight = ((v) => (v ? v : 0))(
      (await shell.boundingBox())?.height,
    )
    expect(vaultHeight).toBeGreaterThan(0)

    await openManagePage(page, ManagePage.Import)
    await expect(page.getByTestId('dashboard-vault-import')).toBeVisible()
    await expect(page.getByTestId('keyrings-hub')).toBeVisible()

    await openVaultPage(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    const vaultAgainHeight = ((v) => (v ? v : 0))(
      (await shell.boundingBox())?.height,
    )
    expect(vaultAgainHeight).toBeCloseTo(vaultHeight, 0)
  })

  test('keeps the mobile vault fixed to the horizontal viewport', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    await expect
      .poll(() =>
        page.evaluate(() => ({
          clientWidth: document.documentElement.clientWidth,
          scrollWidth: document.documentElement.scrollWidth,
        })),
      )
      .toEqual({ clientWidth: 390, scrollWidth: 390 })

    await page.evaluate(() => window.scrollTo({ left: 100, top: 0 }))
    await expect.poll(() => page.evaluate(() => window.scrollX)).toBe(0)
    await expect(page.getByTestId('authenticated-shell')).toHaveCSS(
      'touch-action',
      'pan-y pinch-zoom',
    )

    const mobileToolsTrigger = page.getByTestId('header-mobile-tools-btn')
    await expect(mobileToolsTrigger).toBeVisible()
    await expect(mobileToolsTrigger).toBeInViewport()
    await mobileToolsTrigger.click()

    const mobileTools = page.getByTestId('header-mobile-tools')
    await expect(mobileTools).toBeVisible()

    for (const testId of [
      'header-language-select',
      'header-mobile-theme-toggle-btn',
      'header-mobile-lock-vault-btn',
    ]) {
      const control = mobileTools.getByTestId(testId)
      await expect(control).toBeVisible()
      await expect(control).toBeInViewport()
    }
  })

  test('opens details in place of the compact list and beside the wide list', async ({
    page,
  }) => {
    await addSecret(page, 'Mobile API key', 'test-value')
    const row = page.getByTestId('secret-row-toggle')
    const search = page.getByTestId('search-secrets')
    const back = page.getByTestId('secret-detail-back')
    const detail = page.getByTestId('secret-detail')

    for (const width of [320, 390, 768]) {
      await page.setViewportSize({ width, height: 640 })
      await expect(search).toBeVisible()
      await row.press('Enter')
      await expect(back).toBeFocused()
      await expect(back).toBeInViewport()
      await expect(detail).toBeVisible()
      await expect(row).toBeHidden()
      await expect(search).toBeHidden()
      await page.keyboard.press('Enter')
      await expect(row).toBeFocused()
      await expect(row).toBeInViewport()
      await expect(detail).toBeHidden()
      await expect(search).toBeVisible()
    }

    await page.setViewportSize({ width: 1280, height: 800 })
    await row.click()
    await expect(detail).toBeVisible()
    await expect(back).toBeHidden()
    await expect(row).toBeVisible()
    const rowRight = await row.evaluate(
      (el) => el.getBoundingClientRect().right,
    )
    expect(
      await detail.evaluate((el) => el.getBoundingClientRect().left),
    ).toBeGreaterThanOrEqual(rowRight)

    const panel = page.getByTestId('vault-panel')
    await row.focus()
    await panel.evaluate((el) => {
      el.style.maxWidth = '640px'
    })
    await expect(back).toBeFocused()
    await expect(row).toBeHidden()
    await panel.evaluate((el) => el.style.removeProperty('max-width'))
    await expect(row).toBeFocused()
    await expect(back).toBeHidden()
    await expect(detail).toBeVisible()
  })

  test('Back restores the scrolled list and the invoking row', async ({
    page,
  }) => {
    for (const label of ['First', 'Second', 'Third', 'Fourth']) {
      await addSecret(page, label, 'test-value')
    }
    await page.setViewportSize({ width: 390, height: 320 })
    const row = page.getByTestId('secret-row-toggle').last()
    await row.scrollIntoViewIfNeeded()
    await row.focus()
    const scroll = () => page.evaluate(() => window.scrollY)
    const before = await scroll()
    expect(before).toBeGreaterThan(0)
    await row.press('Enter')
    const back = page.getByTestId('secret-detail-back')
    await expect(back).toBeFocused()
    await expect.poll(scroll).toBeLessThan(before)
    await back.click()
    await expect(row).toBeFocused()
    await expect.poll(scroll).toBe(before)

    await row.press('Enter')
    await expect(back).toBeFocused()
    await page.setViewportSize({ width: 390, height: 260 })
    await page.keyboard.press('Enter')
    await expect(row).toBeFocused()
    await expect(row).toBeInViewport({ ratio: 1 })
  })

  test('keeps localized management navigation below phone content and beside wide content', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 640 })
    await openManagePage(page, ManagePage.Settings)
    const russian = page
      .getByTestId('browser-settings-panel')
      .getByTestId('language-choice-ru')
    await russian.click()
    await expect(russian).toHaveAttribute('aria-checked', 'true')
    const nav = page.getByTestId('keyring-navigation')
    const settings = nav.getByTestId('keyring-nav-settings')
    const devices = nav.getByTestId('keyring-nav-devices')
    await expect(settings).toHaveAttribute('aria-current', 'page')
    for (const section of [
      'overview',
      'vaults',
      'sync',
      'devices',
      'keys',
      'settings',
    ]) {
      const button = nav.getByTestId('keyring-nav-' + section)
      await expect(button).toBeInViewport({ ratio: 1 })
      expect(
        await button.evaluate((el) => el.getBoundingClientRect().height),
      ).toBeGreaterThanOrEqual(44)
    }
    expect(
      await nav.evaluate((el) => el.getBoundingClientRect().top),
    ).toBeGreaterThan(
      await russian.evaluate((el) => el.getBoundingClientRect().bottom),
    )
    await devices.click()
    const panel = page.getByTestId('vault-devices-panel')
    await expect(panel).toBeVisible()
    await expect(devices).toHaveAttribute('aria-current', 'page')
    await expect(settings).not.toHaveAttribute('aria-current', 'page')

    await page.setViewportSize({ width: 1280, height: 800 })
    await expect(devices).toBeInViewport()
    await expect
      .poll(
        async () =>
          (await nav.evaluate((el) => el.getBoundingClientRect().right)) <=
          (await panel.evaluate((el) => el.getBoundingClientRect().left)),
      )
      .toBe(true)
    await nav.getByTestId('keyring-nav-keys').press('Enter')
    await expect(
      page.getByTestId('keyring-page').getByRole('heading', { level: 1 }),
    ).toBeFocused()
    const overview = nav.getByTestId('keyring-nav-overview')
    await overview.press('Enter')
    await expect(overview).toHaveAttribute('aria-current', 'page')
    await expect(page.getByTestId('keyrings-workspace')).toBeFocused()
    await settings.click()
    await expect(russian).toHaveAttribute('aria-checked', 'true')
  })

  test('keeps a keyring page and its status line reachable in a short viewport', async ({
    page,
  }) => {
    const viewport = { width: 1280, height: 600 }
    await page.setViewportSize(viewport)
    await openManagePage(page, ManagePage.Devices)

    const status = page.getByTestId('vault-status-bar')
    // A quiet status line with nothing to report renders nothing; a message
    // brings it back, and it must stay within reach.
    await page.evaluate(() => {
      const vault = (
        window as Window & { __nookVault?: Pick<VaultState, 'successMsg'> }
      ).__nookVault
      if (!vault) throw new Error('Vault runtime is not exposed')
      vault.successMsg = 'Saved'
    })
    await status.scrollIntoViewIfNeeded()
    await expect(status).toBeInViewport()
  })

  test('keeps secure-note editing and navigation usable above the mobile keyboard', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-secure-note').click()

    await expect(page.getByTestId('page-bar-back')).toBeVisible()
    await expect(page.getByTestId('vault-extension-install')).toHaveCount(0)
    await expect(page.getByTestId('add-secret-cancel-btn')).toBeInViewport()
    await expect(page.getByTestId('save-secret-btn')).toBeInViewport()

    await page.getByTestId('add-secret-cancel-btn').click()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-secure-note').click()

    await page.getByTestId('secret-label').fill('Mobile note')
    const draft = page.getByTestId('secret-value')
    await draft.fill('Unsaved note')
    await page.setViewportSize({ width: 1280, height: 800 })
    await expect(draft).toHaveValue('Unsaved note')
    await draft.focus()
    await page.setViewportSize({ width: 390, height: 500 })

    await expect(draft).toHaveValue('Unsaved note')
    await expect(page.getByTestId('secret-label')).toHaveValue('Mobile note')
    await page.getByTestId('markdown-editor').scrollIntoViewIfNeeded()
    await expect(page.getByTestId('vault-extension-install')).toHaveCount(0)
    await expect(page.getByTestId('markdown-editor')).toBeInViewport()
    await expect(page.getByTestId('save-secret-btn')).toBeInViewport()
    await expect(page.getByTestId('add-secret-cancel-btn')).toBeInViewport()
    await expect(page.getByTestId('page-bar-back')).toBeInViewport()
    await expect
      .poll(() =>
        page.evaluate(() => ({
          clientWidth: document.documentElement.clientWidth,
          scrollWidth: document.documentElement.scrollWidth,
        })),
      )
      .toEqual({ clientWidth: 390, scrollWidth: 390 })

    await openManagePage(page, ManagePage.Sync)
    await expect(page.getByTestId('keyring-page')).toBeVisible()
    await expect(page.getByTestId('vault-admin-panel')).toBeVisible()
    await openVaultPage(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
  })
})
