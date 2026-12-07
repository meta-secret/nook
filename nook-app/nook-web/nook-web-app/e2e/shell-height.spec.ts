import { expect, test } from './fixtures'
import {
  clearBrowserVault,
  connectLocalVault,
  UI_TIMEOUT_MS,
  openVaultPage,
  openManagePage,
  ManagePage,
} from './helpers'

test.describe('authenticated shell height', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/app/')
    await clearBrowserVault(page)
    await page.reload()
    await connectLocalVault(page)
    await expect(page.getByTestId('authenticated-shell')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
  })

  test('draws the vault toolbar, filters and status without border lines', async ({
    page,
  }) => {
    for (const id of [
      'vault-section-switch',
      'search-secrets',
      'add-secret-btn',
      'secret-type-filter',
      'secret-type-filter-login',
      'vault-status-bar',
    ]) {
      const element = page.getByTestId(id)
      await expect(element).toBeVisible()
      const paintedSides = await element.evaluate((node) => {
        const style = getComputedStyle(node)
        return ['top', 'right', 'bottom', 'left'].filter((side) => {
          const property = `border-${side}-`
          const color = style.getPropertyValue(`${property}color`)
          return (
            parseFloat(style.getPropertyValue(`${property}width`)) > 0 &&
            !['none', 'hidden'].includes(
              style.getPropertyValue(`${property}style`),
            ) &&
            color !== 'transparent' &&
            !/(?:,|\/)\s*0(?:\.0+)?%?\s*\)$/.test(color)
          )
        })
      })
      expect(paintedSides, id).toEqual([])
    }
  })

  test('keeps consistent height between the vault page and its import page', async ({
    page,
  }) => {
    const shell = page.getByTestId('authenticated-shell')

    await expect(page.getByTestId('vault-panel')).toBeVisible()
    const vaultHeight = ((v) => (v ? v : 0))(
      (await shell.boundingBox())?.height,
    )
    expect(vaultHeight).toBeGreaterThan(0)

    await openManagePage(page, ManagePage.Import)
    const importHeight = ((v) => (v ? v : 0))(
      (await shell.boundingBox())?.height,
    )
    expect(importHeight).toBeCloseTo(vaultHeight, 0)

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

  test('keeps an identity page and its status line reachable in a short viewport', async ({
    page,
  }) => {
    const viewport = { width: 1280, height: 600 }
    await page.setViewportSize(viewport)
    await openManagePage(page, ManagePage.Devices)

    const status = page.getByTestId('vault-status-bar')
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
    await page.getByTestId('secret-value').focus()
    await page.setViewportSize({ width: 390, height: 500 })

    await page.getByTestId('markdown-editor').scrollIntoViewIfNeeded()
    await expect(page.getByTestId('vault-extension-install')).toHaveCount(0)
    await expect(page.getByTestId('markdown-editor')).toBeInViewport()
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
    await expect(page.getByTestId('identity-page')).toBeVisible()
    await expect(page.getByTestId('vault-admin-panel')).toBeVisible()
    await openVaultPage(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
  })
})
