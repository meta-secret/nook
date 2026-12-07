import { expect, test } from './fixtures'
import { expectLoginGateAfterLoad } from './helpers'

// The combined production preview mounts the independently built nokey.sh
// artifact at /site. The default local Vite server serves the same public
// surface at /, so Playwright config supplies the matching path.
const PUBLIC_SITE_PATH =
  process.env.NOOK_E2E_ASSEMBLED_PREVIEW === 'true' ? '/site' : ''
const deploymentUrl = (configured: unknown, fallback: string) =>
  (typeof configured === 'string' && configured.trim()
    ? configured.trim()
    : fallback
  ).replace(/\/+$/, '')
const SITE_URL = deploymentUrl(process.env.VITE_SITE_URL, 'https://nokey.sh')
const SIMPLE_APP_URL = deploymentUrl(
  process.env.VITE_SIMPLE_APP_URL,
  'https://simple.nokey.sh',
)
const SENTINEL_APP_URL = deploymentUrl(
  process.env.VITE_SENTINEL_APP_URL,
  'https://sentinel.nokey.sh',
)

test.describe('legal pages', () => {
  test('serves static privacy policy at /privacy.html', async ({ page }) => {
    await page.goto(`${PUBLIC_SITE_PATH}/privacy.html`)
    await expect(page.locator('h1')).toHaveText('Privacy Policy')
    await expect(page.locator('body')).toContainText('zero-knowledge')
    await expect(page.locator('#app')).toHaveCount(0)
    await expect(page).toHaveTitle(/Nook Privacy Policy/)
    await expect(page.getByRole('columnheader', { name: 'Data' })).toHaveCSS(
      'border-bottom-width',
      '0px',
    )
  })

  test('serves static terms at /terms.html and links between documents', async ({
    page,
  }) => {
    await page.goto(`${PUBLIC_SITE_PATH}/terms.html`)
    await expect(page.locator('h1')).toHaveText('Terms of Service')
    await expect(page.locator('body')).toContainText('as is')
    await page.locator('header a[href="./privacy.html"]').click()
    await expect(page.locator('h1')).toHaveText('Privacy Policy')
  })

  test('shows public links in the vault app footer', async ({ page }) => {
    await page.goto('/app/')
    await expectLoginGateAfterLoad(page)
    await expect(
      page.getByTestId('first-run-create-identity-btn'),
    ).toBeVisible()
    await expect(page.getByTestId('footer-about-link')).toHaveAttribute(
      'href',
      '/',
    )
    await expect(page.getByTestId('footer-privacy-link')).toHaveAttribute(
      'href',
      '/privacy.html',
    )
    await expect(page.getByTestId('footer-terms-link')).toHaveAttribute(
      'href',
      '/terms.html',
    )
  })

  test('serves the public landing page at the site root', async ({ page }) => {
    await page.route(
      'https://api.github.com/repos/meta-secret/nook',
      async (route) => {
        await route.fulfill({
          json: {
            stargazers_count: 12_345,
          },
        })
      },
    )
    await page.goto(`${PUBLIC_SITE_PATH}/`)
    await expect(page.locator('h1')).toHaveText('Keys,not accounts.')
    await expect(page).toHaveTitle('Nook — Keys, not accounts')
    await expect(page.locator('link[rel="canonical"]')).toHaveAttribute(
      'href',
      'https://nokey.sh/',
    )
    const structuredData = await page
      .locator('script[type="application/ld+json"]')
      .innerHTML()
    expect(JSON.parse(structuredData)).toMatchObject({
      '@context': 'https://schema.org',
      '@type': 'WebApplication',
      name: 'Nook',
      url: 'https://nokey.sh/',
    })
    await expect(page.getByTestId('hero-cta-simple')).toHaveAttribute(
      'href',
      `${SIMPLE_APP_URL}/`,
    )
    await expect(page.getByTestId('hero-cta-sentinel')).toHaveAttribute(
      'href',
      `${SENTINEL_APP_URL}/`,
    )
    await expect(page.getByTestId('hero-extension-link')).toHaveAttribute(
      'href',
      '#browser-extension',
    )
    await expect(
      page.locator('footer a[href="#browser-extension"]'),
    ).toHaveText('Browser extension')
    await expect(page.getByTestId('hero-cta-secondary')).toHaveCount(0)
    await expect(page.locator('#architecture')).toHaveCount(1)
    await expect(page.locator('#app')).toHaveCount(0)
    await expect(page.getByTestId('landing-theme-toggle')).toBeVisible()
    await expect(page.getByTestId('landing-github-stars')).toHaveAttribute(
      'href',
      'https://github.com/meta-secret/nook',
    )
    await expect(page.getByTestId('landing-github-stars')).toHaveAttribute(
      'target',
      '_blank',
    )
    await expect(page.getByTestId('landing-github-star-count')).toHaveText(
      '12.3K',
    )
    await expect(page.getByTestId('landing-github-stars')).toHaveAttribute(
      'aria-label',
      'View Nook on GitHub · GitHub stars: 12,345',
    )
  })

  test('offers the extension only while the desktop window is wide enough', async ({
    page,
  }) => {
    let requests = 0
    await page.route('**/downloads/extension.json', async (route) => {
      requests += 1
      await route.fulfill({ status: 404 })
    })
    await page.setViewportSize({ width: 767, height: 900 })
    await page.goto(`${PUBLIC_SITE_PATH}/`)
    const hero = page.getByTestId('hero-extension-link')
    const footer = page.locator('footer a[href="#browser-extension"]')
    const install = page.locator('#browser-extension')
    await expect(hero).toBeHidden()
    await expect(footer).toBeHidden()
    await expect(install).toBeHidden()
    await expect(page.getByTestId('hero-cta-simple')).toBeVisible()
    await expect(page.getByTestId('hero-cta-sentinel')).toBeVisible()
    expect(requests).toBe(0)

    await page.setViewportSize({ width: 768, height: 900 })
    await expect(hero).toBeVisible()
    await expect(footer).toBeVisible()
    await expect(install).toBeVisible()
    await expect.poll(() => requests).toBe(1)
    await page.setViewportSize({ width: 375, height: 800 })
    await expect(hero).toBeHidden()
    await expect(footer).toBeHidden()
    await expect(install).toBeHidden()
    await page.setViewportSize({ width: 1280, height: 900 })
    await expect(install).toBeVisible()
    expect(requests).toBe(1)
  })

  test.describe('wide tablet', () => {
    test.use({
      userAgent: 'Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) Mobile/15E148',
      viewport: { width: 1180, height: 820 },
    })

    test('keeps vault and legal links without promoting installation', async ({
      page,
    }) => {
      await page.goto(`${PUBLIC_SITE_PATH}/#browser-extension`)
      await expect(
        page.locator('a[href="#browser-extension"]:visible'),
      ).toHaveCount(0)
      await expect(page.locator('#browser-extension')).toBeHidden()
      await expect(page.getByTestId('hero-cta-simple')).toBeVisible()
      await expect(page.getByTestId('hero-cta-sentinel')).toBeVisible()
      await expect(
        page.locator('footer a[href="./privacy.html"]'),
      ).toBeVisible()
      await expect(page.locator('footer a[href="./terms.html"]')).toBeVisible()
    })
  })

  test('uses the Chrome Web Store for production extension installs', async ({
    page,
  }) => {
    const extensionId = 'abcdefghijklmnopabcdefghijklmnop'
    await page.route('**/downloads/extension.json', async (route) => {
      await route.fulfill({
        json: {
          schema_version: 2,
          channel: 'production',
          version: '1.2.3',
          extension_id: extensionId,
          install_method: 'chrome_web_store',
          install_url: `https://chromewebstore.google.com/detail/${extensionId}`,
        },
      })
    })
    await page.goto(`${PUBLIC_SITE_PATH}/`)

    const action = page.getByTestId('extension-install-action')
    await expect(action).toHaveText('Add to Chrome')
    await expect(action).toHaveAttribute(
      'href',
      `https://chromewebstore.google.com/detail/${extensionId}`,
    )
    await expect(page.getByTestId('extension-store-note')).toBeVisible()
    await expect(page.getByTestId('extension-manual-instructions')).toBeHidden()
    await expect(page.getByTestId('extension-install-status')).toContainText(
      'Channel: production · Version: 1.2.3',
    )
  })

  test('uses the channel ZIP and manual instructions for preview installs', async ({
    page,
  }) => {
    let downloadUrl = ''
    await page.route('**/downloads/extension.json', async (route) => {
      downloadUrl = route
        .request()
        .url()
        .replace('extension.json', 'nook-passwords-pr-431.zip')
      await route.fulfill({
        json: {
          schema_version: 2,
          channel: 'pr-431',
          version: '1.2.3',
          extension_id: 'abcdefghijklmnopabcdefghijklmnop',
          download_url: downloadUrl,
          install_method: 'manual_zip',
          install_url: downloadUrl,
        },
      })
    })
    await page.goto(`${PUBLIC_SITE_PATH}/`)

    const action = page.getByTestId('extension-install-action')
    await expect(action).toHaveText('Download extension ZIP')
    await expect(action).toHaveAttribute('href', downloadUrl)
    await expect(action).toHaveAttribute('download', '')
    await expect(
      page.getByTestId('extension-manual-instructions'),
    ).toBeVisible()
    await expect(page.getByTestId('extension-store-note')).toBeHidden()

    await page.getByTestId('hero-extension-link').click()
    await expect(page.locator('#browser-extension')).toBeInViewport()
  })

  test('starts dark and respects saved system and manual themes', async ({
    page,
  }) => {
    await page.addInitScript(() => {
      if (sessionStorage.getItem('landing-theme-test-initialized')) return
      localStorage.removeItem('nook_color_mode')
      sessionStorage.setItem('landing-theme-test-initialized', 'true')
    })
    await page.emulateMedia({ colorScheme: 'light' })
    await page.goto(`${PUBLIC_SITE_PATH}/`)

    const root = page.locator('html')
    const toggle = page.getByTestId('landing-theme-toggle')
    const loginIcon = page.locator('#view-browser [data-tone="jade"]')
    await expect(root).toHaveAttribute('data-theme', 'dark')
    await expect(toggle).toHaveAttribute('aria-label', /light/i)
    await expect(loginIcon).toHaveCSS('background-color', 'rgb(32, 58, 53)')

    await page.evaluate(() => localStorage.setItem('nook_color_mode', 'system'))
    await page.reload()
    await expect(root).toHaveAttribute('data-theme', 'light')
    await expect(toggle).toHaveAttribute('aria-label', /dark/i)
    await expect(loginIcon).toHaveCSS('background-color', 'rgb(216, 237, 230)')

    await page.emulateMedia({ colorScheme: 'dark' })
    await expect(root).toHaveAttribute('data-theme', 'dark')
    await expect(toggle).toHaveAttribute('aria-label', /light/i)

    await toggle.click()
    await expect(root).toHaveAttribute('data-theme', 'light')
    await page.emulateMedia({ colorScheme: 'light' })
    await page.emulateMedia({ colorScheme: 'dark' })
    await expect(root).toHaveAttribute('data-theme', 'light')
    await page.reload()
    await expect(root).toHaveAttribute('data-theme', 'light')
    await page.goto(`${PUBLIC_SITE_PATH}/privacy.html`)
    await expect(root).toHaveAttribute('data-theme', 'light')
    await page.evaluate(() => localStorage.setItem('nook_color_mode', 'system'))
    await page.goto(`${PUBLIC_SITE_PATH}/terms.html`)
    await expect(root).toHaveAttribute('data-theme', 'dark')
    await page.emulateMedia({ colorScheme: 'light' })
    await expect(root).toHaveAttribute('data-theme', 'light')
  })

  test('localizes the landing page without translating protocol names', async ({
    page,
  }) => {
    await page.route(
      'https://api.github.com/repos/meta-secret/nook',
      async (route) => {
        await route.fulfill({
          json: {
            stargazers_count: 12_345,
          },
        })
      },
    )
    await page.addInitScript(() => localStorage.setItem('nook_locale', 'ru'))
    await page.goto(`${PUBLIC_SITE_PATH}/`)

    await expect(page.locator('html')).toHaveAttribute('lang', 'ru')
    await expect(page.locator('h1')).toHaveText('Ключи,не аккаунты.')
    await expect(page).toHaveTitle('Nook — Ключи, не аккаунты')
    await expect(page.locator('.lead')).toContainText(
      'Храните пароли и секреты',
    )
    await expect(page.getByTestId('hero-extension-link')).toHaveText(
      'Установить расширение для браузера',
    )
    await expect(page.getByTestId('landing-github-stars')).toHaveAttribute(
      'aria-label',
      'Открыть Nook на GitHub · Звёзды на GitHub: 12 345',
    )
    await expect(
      page.getByRole('button', { name: 'Shamir Secret Sharing', exact: true }),
    ).toBeVisible()
    await expect(
      page.getByRole('button', {
        name: 'AES-256-GCM authenticated encryption',
        exact: true,
      }),
    ).toBeVisible()

    const shamir = page.getByRole('button', {
      name: 'Shamir Secret Sharing',
      exact: true,
    })
    await shamir.hover()
    await expect(page.locator('.readout-title')).toHaveText(
      'Shamir Secret Sharing',
    )
    await expect(page.locator('.readout-detail')).toContainText(
      'Shamir Secret Sharing лежит в основе',
    )

    await page.getByRole('button', { name: 'English' }).click()
    await expect(page.locator('html')).toHaveAttribute('lang', 'en')
    await expect(page.locator('h1')).toHaveText('Keys,not accounts.')
    await expect
      .poll(() => page.evaluate(() => localStorage.getItem('nook_locale')))
      .toBe('en')
  })

  test('keeps the vault map and site navigation usable at mobile widths', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 800 })
    await page.goto(`${PUBLIC_SITE_PATH}/`)
    const menu = page.getByRole('button', { name: 'Navigation menu' })
    await menu.click()
    await expect(menu).toHaveAttribute('aria-expanded', 'true')
    await expect(
      page.getByRole('navigation').getByRole('link', { name: 'Privacy' }),
    ).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(menu).toBeFocused()
    await expect(menu).toHaveAttribute('aria-expanded', 'false')

    const browser = page.getByRole('radio', {
      name: 'Your browser',
      exact: true,
    })
    const browserChoice = page.locator('label').filter({ has: browser })
    const selectedFill = await browserChoice.evaluate(
      (label) => getComputedStyle(label).backgroundColor,
    )
    await page.getByTestId('hero-cta-sentinel').focus()
    await page.keyboard.press('Tab')
    await expect(browser).toBeFocused()
    await expect(browserChoice).not.toHaveCSS('background-color', selectedFill)
    await expect(browserChoice).not.toHaveCSS(
      'background-color',
      'rgba(0, 0, 0, 0)',
    )
    await expect(browserChoice).toHaveCSS('outline-style', 'none')
    await expect(browserChoice).toHaveCSS('border-top-width', '0px')
    await expect(page.locator('.vault-map')).toHaveCSS(
      'border-top-width',
      '0px',
    )
    await expect(
      page.getByRole('heading', { name: 'Vault items' }),
    ).toBeVisible()
    await expect(
      page.getByText('mail.example.com', { exact: true }).first(),
    ).toBeVisible()

    const storage = page.getByRole('radio', {
      name: 'Your storage',
      exact: true,
    })
    await page.keyboard.press('ArrowRight')
    await expect(storage).toBeFocused()
    await expect(storage).toBeChecked()
    await expect(
      page.getByRole('heading', { name: 'Storage locations' }),
    ).toBeVisible()
    await expect(
      page.getByRole('heading', { name: 'Vault items' }),
    ).toBeHidden()
    await expect(
      page.getByText('Sync is optional.', { exact: false }),
    ).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(
      page.getByRole('radio', { name: 'Approved devices' }),
    ).toBeChecked()
    await expect(
      page.getByRole('heading', { name: 'Device access' }),
    ).toBeVisible()
    const diagramBox = await page.locator('.vault-map').boundingBox()
    const actionsBox = await page.locator('.actions').boundingBox()
    if (!diagramBox || !actionsBox)
      throw new Error('Expected actions and vault map')
    expect(diagramBox.y - actionsBox.y - actionsBox.height).toBeGreaterThan(0)
    expect(diagramBox.x + diagramBox.width).toBeLessThanOrEqual(320)

    await page.getByRole('button', { name: 'Русский' }).click()
    await expect(
      page.getByRole('radio', { name: 'Одобренные устройства' }),
    ).toBeChecked()
    await expect(
      page.getByRole('heading', { name: 'Доступ устройств' }),
    ).toBeVisible()
    await expect(page.locator('#detail-devices')).toContainText(
      'Каждому новому устройству',
    )
  })

  test('serves static public about page without the app bundle', async ({
    page,
  }) => {
    await page.goto(`${PUBLIC_SITE_PATH}/about.html`)
    await expect(page.locator('h1')).toHaveText('Keys,not accounts.')
    await expect(page.locator('body')).toContainText(
      'Keep passwords and secrets in an encrypted vault on this device.',
    )
    await expect(page.locator('body')).toContainText(
      'SLIP-0039 mnemonic shares',
    )
    await expect(
      page.getByRole('radio', { name: 'Your browser', exact: true }),
    ).toBeChecked()
    await expect(
      page.getByRole('radio', { name: 'Your storage', exact: true }),
    ).toBeVisible()
    await expect(page.locator('link[rel="canonical"]')).toHaveAttribute(
      'href',
      'https://nokey.sh/',
    )
    await expect(page.locator('#app')).toHaveCount(0)
  })

  test('exposes an interactive cryptographic inventory', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'no-preference' })
    await page.goto(`${PUBLIC_SITE_PATH}/`)

    const terms = page.locator('.crypto-term')
    await expect(terms).toHaveCount(17)

    const hkdf = page.getByRole('button', {
      name: 'HKDF-SHA256',
      exact: true,
    })
    await hkdf.hover()
    await expect(page.locator('.readout-code')).toHaveText(
      'HKDF_SHA256 · DERIVE',
    )
    await expect(page.locator('.readout-title')).toHaveText('HKDF-SHA256')
    await expect(page.locator('.readout-detail')).toContainText(
      'Domain-separated HKDF-SHA256',
    )
    await expect(hkdf).toHaveAttribute('aria-pressed', 'true')

    await page
      .getByRole('button', { name: 'Shamir Secret Sharing', exact: true })
      .focus()
    await expect(page.locator('.readout-title')).toHaveText(
      'Shamir Secret Sharing',
    )
  })

  test('publishes the canonical crawl configuration', async ({ request }) => {
    const robotsResponse = await request.get(`${PUBLIC_SITE_PATH}/robots.txt`)
    expect(robotsResponse.ok()).toBe(true)
    const robots = await robotsResponse.text()
    expect(robots).toContain('Allow: /$')
    expect(robots).toContain('Disallow: /app/')
    expect(robots).toContain(`Sitemap: ${SITE_URL}/sitemap.xml`)

    const sitemapResponse = await request.get(`${PUBLIC_SITE_PATH}/sitemap.xml`)
    expect(sitemapResponse.ok()).toBe(true)
    const sitemap = await sitemapResponse.text()
    expect(sitemap).toContain(`<loc>${SITE_URL}/</loc>`)
    expect(sitemap).toContain(`<loc>${SITE_URL}/privacy.html</loc>`)
    expect(sitemap).toContain(`<loc>${SITE_URL}/terms.html</loc>`)
    expect(sitemap).not.toContain('/app/</loc>')

    const obsoleteSchemaResponse = await request.get(
      `${PUBLIC_SITE_PATH}/schema.xml`,
    )
    expect(obsoleteSchemaResponse.status()).toBe(404)
  })

  test('returns to home from static legal page brand link', async ({
    page,
  }) => {
    await page.goto(`${PUBLIC_SITE_PATH}/privacy.html`)
    await page.locator('header a.brand').click()
    await expect(page).toHaveURL(`${PUBLIC_SITE_PATH}/`)
  })
})
