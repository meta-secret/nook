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

    await expect(page.getByTestId('header-mobile-tools-btn')).toBeHidden()
    await expect(page.getByTestId('mobile-lock-btn')).toBeInViewport()
    const switcher = page.getByTestId('mobile-keyring-switcher')
    await switcher.click()
    await expect(page.getByTestId('mobile-keyring-create')).toBeVisible()
    await expect(page.getByTestId('mobile-keyring-join')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(switcher).toBeFocused()
    await page.getByTestId('mobile-vault-actions-btn').click()
    await page.getByTestId('mobile-action-import').click()
    await expect(page.getByTestId('import-category-managers')).toBeVisible()
    await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
    await expect(page.getByTestId('mobile-header')).toBeHidden()
    await page.getByTestId('mobile-page-back').click()
    await expect(page.getByTestId('mobile-tab-secrets')).toHaveAttribute(
      'aria-current',
      'page',
    )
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
      if (width < 768)
        await expect(page.getByTestId('mobile-tab-bar')).toBeVisible()
      else await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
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
    await expect(page.getByTestId('mobile-tab-bar')).toBeVisible()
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

  test('keeps localized phone tabs and restores desktop management navigation', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 640 })
    const tabs = page.getByTestId('mobile-tab-bar')
    await tabs.getByTestId('mobile-tab-more').click()
    await expect(page.getByTestId('mobile-theme')).toBeVisible()
    await page.getByTestId('header-language-select').click()
    await page.getByTestId('header-language-option-ru').click()
    await expect(page.locator('html')).toHaveAttribute('lang', 'ru')
    for (const section of ['secrets', 'sync', 'keys', 'more']) {
      const button = tabs.getByTestId('mobile-tab-' + section)
      await expect(button).toBeInViewport({ ratio: 1 })
      expect(
        await button.evaluate((el) => el.getBoundingClientRect().height),
      ).toBeGreaterThanOrEqual(44)
      await button.click()
      await expect(button).toHaveAttribute('aria-current', 'page')
      if (section === 'secrets')
        await expect(page.getByTestId('vault-panel')).toBeVisible()
      else
        await expect(page.getByTestId('mobile-shell-body')).toHaveAttribute(
          'data-tab',
          section,
        )
      await expect(page.getByTestId('keyring-navigation')).toBeHidden()
      await expect
        .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
        .toBe(320)
    }
    await page.getByTestId('mobile-manage-vaults').click()
    await expect(page.getByTestId('mobile-page-back')).toBeInViewport()
    await expect(tabs).toBeHidden()
    await page.getByTestId('mobile-page-back').click()
    await expect(page.getByTestId('mobile-tab-more')).toHaveAttribute(
      'aria-current',
      'page',
    )
    await expect(page.getByTestId('mobile-manage-vaults')).toBeFocused()
    await page.setViewportSize({ width: 1280, height: 800 })
    await expect(tabs).toBeHidden()
    const russian = page
      .getByTestId('browser-settings-panel')
      .getByTestId('language-choice-ru')
    const nav = page.getByTestId('keyring-navigation')
    const settings = nav.getByTestId('keyring-nav-settings')
    const devices = nav.getByTestId('keyring-nav-devices')
    await expect(russian).toHaveAttribute('aria-checked', 'true')
    await expect(settings).toHaveAttribute('aria-current', 'page')
    await devices.click()
    const panel = page.getByTestId('vault-devices-panel')
    await expect(panel).toBeVisible()
    await expect(devices).toHaveAttribute('aria-current', 'page')
    await expect(settings).not.toHaveAttribute('aria-current', 'page')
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

    await expect(page.getByTestId('mobile-page-back')).toBeVisible()
    await expect(page.getByTestId('vault-extension-install')).toHaveCount(0)
    await expect(page.getByTestId('add-secret-cancel-btn')).toBeInViewport()
    await expect(page.getByTestId('save-secret-btn')).toBeInViewport()

    const back = page.getByTestId('mobile-page-back')
    await back.click()
    await expect(page.getByTestId('item-type-secure-note')).toBeVisible()
    await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
    await back.click()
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
    await expect(page.getByTestId('mobile-page-back')).toBeInViewport()
    await expect
      .poll(() =>
        page.evaluate(() => ({
          clientWidth: document.documentElement.clientWidth,
          scrollWidth: document.documentElement.scrollWidth,
        })),
      )
      .toEqual({ clientWidth: 390, scrollWidth: 390 })

    await page.getByTestId('add-secret-cancel-btn').click()
    await page.getByTestId('mobile-tab-sync').click()
    await expect(page.getByTestId('mobile-shell-body')).toHaveAttribute(
      'data-tab',
      'sync',
    )
    await page.getByTestId('mobile-tab-secrets').click()
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
  })
})
