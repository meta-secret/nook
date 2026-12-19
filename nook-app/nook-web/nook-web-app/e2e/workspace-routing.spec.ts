import { en as enLocale } from '../tests/fixtures/locales'
import { expect, test } from './fixtures'
import {
  checkSetupPrimary,
  checkSetupIcon,
  checkSetupFocus,
} from './helpers/setup-primary'
import {
  checkDesktopSetup,
  checkDiagramTitle,
  checkFlushDiagram,
  DeviceCaptionLines,
} from './helpers/setup-diagram'
import {
  authorizeDeviceProtection,
  unlockSetupWorkspace,
  expectSetupLocked,
  connectLocalVault,
  createFirstRunKey,
  disableVaultIdleLock,
  readLocalVaultYamlFromIdb,
  revealSecretValue,
  saveApiKeyInVault,
  storeIdOfVaultYaml,
  waitForStorageChainIdle,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  signedSentinelInvitation,
  openVaultPage,
  openKeysPage,
  openOpenVaultPanel,
  openKeyringsPage,
} from './helpers'

test.describe('persistent workspace routing', () => {
  for (const query of [
    'step=invite&keyring=idn_familyabc&mount=saved-cloud',
    'step=cloud&from=keyring',
  ]) {
    test(`starts setup on a fresh browser visiting ${query}`, async ({
      page,
    }) => {
      await page.goto('/setup?' + query)
      await expect(page).toHaveURL(/\/setup$/)
      await expect(
        page.getByTestId('device-protection-setup-btn'),
      ).toBeEnabled()
    })
  }

  test('shows the keyring checklist before opening the new offline vault', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createFirstRunKey(page)
    // Keeping it on this device creates the vault with the default name.
    const name = enLocale.first_run.guide.personal_vault
    const guide = page.getByTestId('setup-guide')
    const open = guide.getByTestId('setup-open-vault')
    const startCloud = guide.getByTestId('setup-start-cloud')
    const steps = guide
      .getByRole('list', { name: 'Setup progress' })
      .getByRole('listitem')
    await expect(open).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await disableVaultIdleLock(page)
    await expect(page).toHaveURL(/\/setup$/)
    await expect(steps.nth(0)).toHaveAttribute('aria-current', 'step')
    await expect(guide.getByTestId('login-vault-name-input')).toHaveCount(0)
    const labels = enLocale.first_run
    const storage = guide.getByTestId('first-run-storage-step')
    await expect(
      storage.getByRole('heading', { name: labels.storage_title }),
    ).toBeVisible()
    await expect(
      storage.getByText(labels.storage_cloud_description),
    ).toBeVisible()
    await expect(
      guide
        .getByTestId('local-setup-progress')
        .locator('[aria-current="step"]'),
    ).toContainText(labels.guide.choose_storage)
    await expect(startCloud.locator('svg:visible')).toHaveCount(2)
    await expect(open.locator('svg:visible')).toHaveCount(2)
    await expect(open).toHaveAccessibleDescription(
      labels.storage_local_description + ' ' + labels.storage_warning,
    )
    await expect(open.getByTestId('setup-local-warning')).toHaveText(
      labels.storage_warning,
    )
    await expect(startCloud).toHaveAccessibleName(labels.guide.sync_with_cloud)
    await expect(startCloud).toHaveAccessibleDescription(
      labels.storage_recommended + ' ' + labels.storage_cloud_description,
    )
    await expect(open).toHaveAccessibleName(labels.guide.use_local)
    await expect(guide.getByTestId('provider-option-oauth-file')).toHaveCount(0)
    await expect(page.getByTestId('header-lock-vault-btn')).toHaveCount(0)
    await expect(
      guide.getByRole('button', { name: 'Lock', exact: true }),
    ).toHaveCount(0)
    await expect(page.getByTestId('keyrings-hub')).toHaveCount(0)
    await expect(page.getByTestId('setup-manage-vaults')).toHaveCount(0)
    await open.click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(page.getByTestId('login-vault-name-input')).toHaveCount(0)
    // The landing leads with the new vault's panel beside its card; the
    // checklist is the card's one closed row until it is opened.
    await expect(page.getByTestId('keyring-card-vault')).toBeVisible()
    await expect(page.getByTestId('keyrings-hero')).toHaveCount(0)
    await expect(page.getByTestId('vault-panel-local')).toBeVisible()
    const details = page.getByTestId('vault-panel-details')
    await expect(details).toBeVisible()
    await expect(details).toHaveJSProperty('open', false)
    const view = page.getByTestId('vault-panel-open')
    await expect(view).toBeInViewport({ ratio: 1 })
    const desktop = page.viewportSize()
    if (!desktop) throw new Error('Missing dashboard viewport')
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(page.getByTestId('mobile-tab-secrets')).toHaveAttribute(
      'aria-current',
      'page',
    )
    await expect(page.getByTestId('mobile-local-banner')).toBeInViewport()
    await expect(page.getByTestId('keyring-card-vault')).toBeHidden()
    await page.setViewportSize(desktop)
    await expect(view).toBeInViewport({ ratio: 1 })
    const toggle = page.getByTestId('keyring-protection-toggle')
    await expect(toggle).toHaveCount(1)
    await expect(toggle).toHaveAttribute('aria-expanded', 'false')
    const checklist = page.getByTestId('keyring-protection')
    await expect(checklist).toHaveCount(0)
    await expect(page.getByTestId('keyring-vault-row')).toContainText(name)
    await expect(page.getByTestId('vault-panel')).toHaveCount(0)
    const row = page.getByTestId('keyring-vault-row')
    const storeId = storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))
    await toggle.click()
    await expect(checklist).toBeVisible()
    const closeChecklist = checklist.getByTestId('keyring-protection-close')
    await expect(closeChecklist).toBeInViewport({ ratio: 1 })
    await closeChecklist.click()
    await expect(toggle).toBeFocused()
    await toggle.click()
    await checklist.getByTestId('keyring-protection-action').click()
    await expect(page).toHaveURL(/\/setup\?step=cloud&from=keyring$/)
    await expect(guide.getByTestId('provider-option-oauth-file')).toBeEnabled()
    await expect(page.getByTestId('storage-providers-section')).toHaveCount(0)
    await guide.getByTestId('setup-back-to-ready').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(toggle).toHaveAttribute('aria-expanded', 'false')
    await expect(row).toHaveAttribute('data-store-id', storeId)
    await toggle.click()
    await checklist.getByTestId('keyring-protection-close').click()
    await expect(checklist).toHaveCount(0)
    await expect(toggle).toBeFocused()
    await openVaultPage(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    const secret = { label: 'Offline access', value: 'synthetic-local-value' }
    await saveApiKeyInVault(page, secret.label, secret.value)
    await expect(
      page.getByTestId('secret-row').filter({ hasText: secret.label }),
    ).toBeVisible()
    await waitForStorageChainIdle(page)

    // The vault offers no sync setup; the setup guide's ready step does.
    await expect(page.getByTestId('vault-start-cloud')).toHaveCount(0)
    await page.goto('/setup')
    await unlockSetupWorkspace(page)
    await expect(page).toHaveURL(/\/setup$/)
    await startCloud.press('Enter')
    await expect(steps.nth(1)).toHaveAttribute('aria-current', 'step')
    await expect(guide.getByTestId('provider-option-oauth-file')).toBeFocused()
    await guide.getByTestId('setup-back-to-ready').press('Enter')
    await expect(steps.nth(0)).toHaveAttribute('aria-current', 'step')
    await expect(startCloud).toBeFocused()
    const origin = new URL(page.url()).origin
    await page.route('**/*', (route) =>
      new URL(route.request().url()).origin === origin
        ? route.fallback()
        : route.abort('internetdisconnected'),
    )
    await page.reload()
    await unlockSetupWorkspace(page)
    await expect(page).toHaveURL(/\/setup$/)
    await expect(open).toBeVisible()
    await open.click()
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await page.getByTestId('header-lock-vault-btn').click()
    await expect(page.getByTestId('login-gate')).toBeVisible()
    await page.goto('/setup')
    const unlock = await expectSetupLocked(page)
    await expect(page.getByRole('main')).not.toContainText(name)
    await expect(page.getByRole('main')).not.toContainText(storeId)
    const locked = page.getByTestId('setup-locked-device')
    const diagram = locked.getByTestId('setup-unlock-diagram')
    const copy = enLocale.first_run.guide
    await expect(diagram.locator('.location-label')).toHaveText([
      copy.my_device,
      copy.my_cloud,
      copy.another_device,
    ])
    await expect(
      diagram.locator(
        'button, a, [role="switch"], [tabindex], .location-label svg',
      ),
    ).toHaveCount(0)
    const lockedTitle = locked.getByRole('heading', { level: 1 })
    await expect(lockedTitle).toHaveText(enLocale.first_run.title)
    await expect(lockedTitle.locator('svg')).toHaveCount(0)
    await expect(unlock.locator('svg.lucide-fingerprint-pattern')).toBeVisible()
    await checkDesktopSetup(locked, unlock)
    const lockedMenu = locked.getByTestId('keyring-more-options')
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme })
      const app = page.getByRole('main')
      if (colorScheme === 'dark') await expect(app).toHaveClass(/dark/)
      else await expect(app).not.toHaveClass(/dark/)
      const colors = await locked.evaluate((root) => {
        // Resolve theme tokens and the hover mix in the browser's color space.
        const sample = document.createElement('span')
        sample.hidden = true
        root.append(sample)
        try {
          const color = (value: string) => {
            sample.style.color = value
            return getComputedStyle(sample).color
          }
          return {
            ink: color('var(--foreground)'),
            paper: color('var(--background)'),
            dim: color('var(--setup-dim)'),
            hover: color(
              'color-mix(in srgb, var(--foreground) 92%, var(--background))',
            ),
          }
        } finally {
          sample.remove()
        }
      })
      await expect(diagram.locator('.source .symbol')).toHaveCSS(
        'color',
        colors.ink,
      )
      await expect(diagram.locator('.source .location-label')).toHaveCSS(
        'color',
        colors.ink,
      )
      for (const side of ['cloud', 'destination']) {
        await expect(diagram.locator('.' + side + ' .symbol')).toHaveCSS(
          'color',
          colors.dim,
        )
      }
      await lockedMenu.focus()
      await diagram.hover()
      await checkSetupPrimary(unlock)
      await checkSetupIcon(unlock)
      await expect(unlock).toHaveCSS('text-decoration-line', 'none')
      await expect(unlock).toHaveCSS('background-color', colors.ink)
      await expect(unlock).toHaveCSS('color', colors.paper)
      await unlock.hover()
      await expect(unlock).toHaveCSS('background-color', colors.hover)
      await expect(unlock).toHaveCSS('box-shadow', 'none')
      await expect(unlock).toHaveCSS('background-image', 'none')
      await lockedMenu.press('Tab')
      await checkSetupFocus(unlock)
      await expect(unlock).toHaveCSS('background-color', colors.ink)
    }
    await page.emulateMedia({ forcedColors: 'active' })
    await expect(unlock).toHaveCSS('text-decoration-line', 'none')
    await expect(unlock).toHaveCSS('box-shadow', 'none')
    await expect(unlock).toHaveCSS('outline-style', 'solid')
    await expect(unlock).toHaveCSS('outline-width', '2px')
    await expect(unlock).toHaveCSS('outline-offset', '3px')
    await page.emulateMedia({ forcedColors: 'none' })
    await checkSetupFocus(unlock)
    // The layout checks below compare the action's resting style.
    await unlock.blur()
    for (const width of [1280, 390, 320]) {
      await page.setViewportSize({ width, height: 844 })
      if (width < 640) {
        await expect(lockedMenu).toHaveCount(0)
        await expect(page.getByTestId('header-mobile-tools-btn')).toBeVisible()
      }
      await checkDiagramTitle(diagram)
      await expect(diagram).toBeInViewport()
      await expect(unlock).toBeInViewport({ ratio: 1 })
      await checkSetupPrimary(unlock)
      const art = await diagram.boundingBox()
      const action = await unlock.boundingBox()
      const title = await lockedTitle.boundingBox()
      if (!art || !action || !title)
        throw new Error('Missing setup unlock controls')
      expect(art.width).toBeCloseTo(action.width, 0)
      expect(art.y + art.height).toBeLessThan(action.y)
      // The title has symmetric desktop gutters for the menu. The diagram
      // still spans the whole action column at every viewport width.
      expect(title.x + title.width / 2).toBeCloseTo(
        action.x + action.width / 2,
        0,
      )
      expect(title.y + title.height).toBeLessThanOrEqual(art.y)
      await checkFlushDiagram(
        diagram,
        { left: action.x, right: action.x + action.width },
        width < 390 ? DeviceCaptionLines.Wrapping : DeviceCaptionLines.One,
      )
      if (width < 640) {
        expect(action.y + action.height).toBeGreaterThan(844 * 0.8)
      }
      expect(
        await diagram.evaluate(
          (el) => el.getAnimations({ subtree: true }).length,
        ),
      ).toBe(0)
      const colors = await diagram
        .locator('.location .symbol')
        .evaluateAll((nodes) =>
          nodes.map((node) => getComputedStyle(node).color),
        )
      expect(colors).toHaveLength(3)
      const [device, cloud, others] = colors
      expect(device).not.toBe(cloud)
      expect(cloud).toBe(others)
    }
    await page.setViewportSize({ width: 1280, height: 844 })
    // Opening the menu must never offer a one-click destructive action.
    await lockedMenu.click()
    await expect(locked.getByTestId('delete-local-vault-button')).toBeVisible()
    await expect(locked.getByTestId('delete-local-vault-confirm')).toHaveCount(
      0,
    )
    await lockedMenu.click()
    await unlock.hover()
    const hoverFill = await unlock.evaluate(
      (el) => getComputedStyle(el).backgroundColor,
    )
    await page.mouse.down()
    try {
      await expect(unlock).toHaveCSS('box-shadow', 'none')
      await expect(unlock).toHaveCSS('background-image', 'none')
      await expect(unlock).not.toHaveCSS('background-color', hoverFill)
    } finally {
      await page.mouse.up()
    }
    await expect(page).toHaveURL(/\/setup$/)
    await expect(steps.nth(0)).toHaveAttribute('aria-current', 'step')
    await expect(guide).toContainText(name)
    await open.click()
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    expect(storeIdOfVaultYaml(await readLocalVaultYamlFromIdb(page))).toBe(
      storeId,
    )
    expect((await revealSecretValue(page, secret.label)) === secret.value).toBe(
      true,
    )

    await page.getByTestId('header-keyrings-btn').click()
    await expect(page).toHaveURL(/\/identities$/)
    const hub = page.getByTestId('keyrings-hub')
    await expect(hub.getByTestId('keyring-vault-row')).toHaveAttribute(
      'data-store-id',
      storeId,
    )
    await expect(guide).toHaveCount(0)
    await hub.getByTestId('keyring-overview-toggle').click()
    await expect(page.getByTestId('keyring-overview')).toBeVisible()
  })

  test('routes between primary pages', async ({ page }) => {
    await connectLocalVault(page)
    const initialHistoryLength = await page.evaluate(() => history.length)
    await page.evaluate(() => {
      document.documentElement.dataset.workspaceRouteEventCount = '0'
      window.addEventListener('popstate', () => {
        const count = Number.parseInt(
          document.documentElement.dataset.workspaceRouteEventCount || '0',
          10,
        )
        document.documentElement.dataset.workspaceRouteEventCount = String(
          count + 1,
        )
      })
    })

    // The keyring panel opens beside the current card; each action and
    // detail opens a page with its own address, and Back returns to it.
    await page.getByTestId('header-keyrings-btn').click()
    await expect(page).toHaveURL(/\/identities$/)
    await openKeyringsPage(page)
    await page.getByTestId('keyring-overview-toggle').first().click()
    await expect(page).toHaveURL(/\/identity$/)
    await expect(page.getByTestId('keyring-overview')).toBeVisible()
    await expect(page.getByTestId('keyring-action-add-sync')).toHaveAttribute(
      'data-lead',
      'true',
    )
    await page.getByTestId('keyring-action-add-sync').click()
    await expect(page).toHaveURL(/\/setup\?step=cloud&from=overview$/)
    await expect(page.getByTestId('setup-cloud-overview')).toBeVisible()
    await page.getByTestId('setup-back-to-ready').click()
    await expect(page).toHaveURL(/\/identity$/)
    await expect(page.getByTestId('keyring-overview')).toBeVisible()
    for (const [row, address, marker] of [
      ['overview-keys', /\/identity\/keys$/, 'keyring-keys'],
      ['overview-open-devices', /\/identity\/devices$/, 'vault-devices-panel'],
      ['overview-open-sync', /\/identity\/sync$/, 'storage-providers-section'],
    ] as const) {
      await page.getByTestId(row).first().click()
      await expect(page).toHaveURL(address)
      await expect(page.getByTestId(marker)).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      if (row === 'overview-open-sync') {
        const addProvider = page.getByTestId('add-provider-btn')
        await expect(addProvider).toHaveCSS('border-radius', '4px')
        await addProvider.click()
        await expect(
          page.getByTestId('provider-option-local-folder'),
        ).toBeVisible()
      }
      await page.getByTestId('keyring-page-back').click()
      await expect(page.getByTestId('keyring-overview')).toBeVisible()
    }
    await page.getByTestId('keyring-overview-close').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(page.getByTestId('keyring-overview')).toHaveCount(0)

    await page.getByTestId('header-keyrings-btn').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(page.getByTestId('keyrings-workspace')).toBeVisible()

    await page.getByTestId('help-open-btn').click()
    await expect(page).toHaveURL(/\/help$/)
    await expect(page.getByTestId('help-page')).toBeVisible()

    expect(await page.evaluate(() => history.length)).toBeGreaterThanOrEqual(
      initialHistoryLength + 5,
    )
    expect(
      await page.evaluate(() =>
        Number.parseInt(
          document.documentElement.dataset.workspaceRouteEventCount || '0',
          10,
        ),
      ),
    ).toBeGreaterThanOrEqual(5)

    await page.evaluate(
      () =>
        new Promise<void>((resolve, reject) => {
          const timeout = window.setTimeout(
            () => reject(new Error('popstate did not fire after history.back')),
            10_000,
          )
          window.addEventListener(
            'popstate',
            () => {
              window.clearTimeout(timeout)
              resolve()
            },
            { once: true },
          )
          history.back()
        }),
    )
    await expect(page).toHaveURL(/\/identities$/)
    await expect(page.getByTestId('keyrings-workspace')).toBeVisible()
    expect(new URL(page.url()).search).toBe('')
  })

  test('keeps earlier workspace paths working', async ({ page }) => {
    await connectLocalVault(page)
    for (const [legacy, current, marker] of [
      ['/admin', /\/identity\/vaults$/, 'vault-admin-vaults-section'],
      ['/onboard', /\/identity\/devices\/add$/, 'add-device-page'],
      ['/vault/devices', /\/identity\/devices$/, 'vault-devices-panel'],
      ['/vault/sync', /\/identity\/sync$/, 'storage-providers-section'],
      ['/settings', /\/identity\/settings$/, 'browser-settings-panel'],
    ] as const) {
      await page.evaluate((path) => {
        history.pushState({}, '', path)
        window.dispatchEvent(new PopStateEvent('popstate'))
      }, legacy)
      await expect(page.getByTestId(marker)).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await page.reload()
      await authorizeDeviceProtection(page)
      await expect(page.getByTestId(marker)).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(page).toHaveURL(current)
    }
  })

  test('unlocking a direct import link returns to the vault on Back', async ({
    page,
  }) => {
    await connectLocalVault(page)
    await page.goto('/vault/import')
    await authorizeDeviceProtection(page)
    await expect(page.getByTestId('vault-import-export-section')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/vault\/import$/)
    await page.getByTestId('page-bar-back').click()
    await expect(page).toHaveURL(/\/vault$/)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
  })

  test('restores a locked Access deep link after authentication', async ({
    page,
  }) => {
    await connectLocalVault(page)
    await page.evaluate(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    // Navigate the current canonical URL as a fresh document. Supplying the
    // deep-link target explicitly keeps Playwright from losing the SPA URL
    // while the locked WASM session tears down during reload.
    await page.goto('/identity/keys')
    // A locked keyring shows the hub; the URL is kept and unlocking resumes it.
    await expect(page.getByTestId('keyrings-hub')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/identity\/keys$/)
    await authorizeDeviceProtection(page)

    await expect(page.getByTestId('keyring-keys')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/identity\/keys$/)
  })

  test('keeps authenticated access available without overflowing a narrow header', async ({
    page,
  }) => {
    await connectLocalVault(page)

    const headerKeyrings = page.getByTestId('header-keyrings-btn')
    const switcherButton = page.getByTestId('mobile-keyring-switcher')
    const moreTab = page.getByTestId('mobile-tab-more')
    const more = page.getByTestId('mobile-more')
    const help = more.getByTestId('mobile-help')

    for (const width of [320, 390, 640, 708]) {
      await page.setViewportSize({ width, height: 844 })
      await expect(headerKeyrings).toBeHidden()
      await expect(page.getByTestId('header-mobile-tools-btn')).toBeHidden()
      await expect(page.getByTestId('header-lock-vault-btn')).toBeHidden()
      await expect(page.getByTestId('header-language-select')).toBeHidden()
      await expect(page.getByTestId('theme-toggle-btn')).toBeHidden()
      await expect(page.getByTestId('help-open-btn')).toBeHidden()
      await expect(switcherButton).toBeInViewport()
      await expect(page.getByTestId('mobile-lock-btn')).toBeInViewport()
      await switcherButton.click()
      const keyrings = page.getByTestId('mobile-keyrings-sheet')
      await expect(
        keyrings.getByTestId('mobile-switcher-new-vault'),
      ).toBeVisible()
      await keyrings.getByTestId('mobile-separate-keys').click()
      await expect(keyrings.getByTestId('mobile-keyring-list')).toBeVisible()
      await page.keyboard.press('Escape')
      await expect(keyrings).toBeHidden()
      await expect(switcherButton).toBeFocused()

      await moreTab.click()
      await expect(more.getByTestId('header-language-select')).toBeVisible()
      await expect(more.getByTestId('mobile-theme')).toBeVisible()
      await expect(help).toBeVisible()
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(width)
      await page.getByTestId('mobile-tab-secrets').click()
      await expect(page.getByTestId('vault-panel')).toBeVisible()
    }

    await moreTab.click()
    await help.click()
    await expect(page.getByTestId('help-page')).toBeVisible()
    await expect(page).toHaveURL(/\/help$/)
    await expect(page.getByTestId('help-header-close')).toHaveCount(0)
    const topics = page.getByTestId('help-topic-toggle')
    await expect(topics).toHaveAttribute('aria-expanded', 'false')
    await topics.click()
    await expect(topics).toHaveAttribute('aria-expanded', 'true')
    const sync = page.getByTestId('help-navigation-sync')
    await sync.press('Escape')
    await expect(topics).toBeFocused()
    await expect(topics).toHaveAttribute('aria-expanded', 'false')
    await topics.press('Enter')
    await sync.click()
    await expect(topics).toHaveAttribute('aria-expanded', 'false')
    await expect(
      page.getByTestId('help-section-sync').getByRole('heading', { level: 2 }),
    ).toBeFocused()
    await page.getByTestId('help-close-btn').click()
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(moreTab).toBeFocused()

    await page.setViewportSize({ width: 1280, height: 844 })
    await expect(moreTab).toBeHidden()
    await expect(headerKeyrings).toBeInViewport()
    await headerKeyrings.click()
    await expect(page.getByTestId('keyrings-workspace')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    const versions = page.getByTestId('dashboard-nook-versions')
    await expect(page.getByTestId('header-releases-link')).toHaveCount(0)
    await expect(versions).toHaveCount(0)
    const switcher = page.getByTestId('keyring-switcher')
    await switcher.press('Enter')
    await expect(page.getByTestId('keyring-more-options')).toHaveCount(0)
    if (await versions.count()) {
      // Native Vite serves an unstamped document. The assembled preview
      // supplies the release build that the picker must display.
      const catalog = enLocale.release_catalog
      await expect(versions).toHaveAccessibleName(
        process.env.NOOK_E2E_ASSEMBLED_PREVIEW === 'true'
          ? /Nook versions v\d+\.\d+\.\d+/
          : catalog.versions + ' ' + catalog.version_unavailable,
      )
      await expect(versions).toHaveAttribute('href', '/releases/')
      await page.getByTestId('access-check-open-btn').focus()
      await page.keyboard.press('Tab')
      await expect(versions).toBeFocused()
      await versions.press('Enter')
      const chooser = page.getByTestId('dashboard-release-panel')
      await expect(chooser).toBeVisible()
      await expect(page).toHaveURL(/\/identities\?panel=versions$/)
      await expect(page.getByTestId('keyring-card')).toBeVisible()
      await chooser.getByTestId('release-return').click()
      await expect(versions).toBeFocused()
      await page.goForward()
      await expect(chooser).toBeVisible()
      await page.goBack()
      await expect(versions).toBeFocused()
    }
  })

  test('does not queue header access while the workspace is not mounted', async ({
    page,
  }) => {
    await connectLocalVault(page)

    for (const route of ['/logs', '/extension-connect']) {
      await page.evaluate((path) => {
        history.pushState({}, '', path)
        window.dispatchEvent(new PopStateEvent('popstate'))
      }, route)

      await expect(page).toHaveURL(route)
      await expect(page.getByTestId('header-keyrings-btn')).toHaveCount(0)
      await expect(page.getByTestId('header-lock-vault-btn')).toBeVisible()
      await expect(page.getByTestId('header-lock-vault-btn')).toBeEnabled()

      await page.setViewportSize({ width: 320, height: 780 })
      await expect(page.getByTestId('header-mobile-tools-btn')).toBeVisible()
      await page.getByTestId('header-mobile-tools-btn').click()
      await expect(
        page.getByTestId('header-mobile-lock-vault-btn'),
      ).toBeVisible()
      await expect(
        page.getByTestId('header-mobile-lock-vault-btn'),
      ).toBeEnabled()
      await expect(page.getByTestId('header-keyrings-btn')).toHaveCount(0)
      await page.keyboard.press('Escape')
      await page.setViewportSize({ width: 1280, height: 720 })

      await page.getByTestId('legal-header-back').click()

      await expect(page).toHaveURL(/\/vault$/)
      await expect(page.getByTestId('vault-panel')).toBeVisible()
      await expect(page.getByTestId('header-keyrings-btn')).toBeVisible()
    }
  })

  test('does not queue header access while an invitation preserves the access gate', async ({
    page,
  }) => {
    await connectLocalVault(page)
    const invitation = await signedSentinelInvitation()

    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, invitation)

    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(page.getByTestId('header-keyrings-btn')).toHaveCount(0)
    await expect(page.getByTestId('header-lock-vault-btn')).toBeVisible()
    await expect(page.getByTestId('header-lock-vault-btn')).toBeEnabled()

    await page.setViewportSize({ width: 320, height: 780 })
    await expect(page.getByTestId('header-mobile-tools-btn')).toBeVisible()
    await page.getByTestId('header-mobile-tools-btn').click()
    await expect(page.getByTestId('header-mobile-lock-vault-btn')).toBeVisible()
    await expect(page.getByTestId('header-mobile-lock-vault-btn')).toBeEnabled()
    await expect(page.getByTestId('header-keyrings-btn')).toHaveCount(0)
    await page.keyboard.press('Escape')

    await page.evaluate(() => {
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await expect(page).toHaveURL(/\/vault$/)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('mobile-keyring-switcher')).toBeVisible()
    await expect(page.getByTestId('keyring-keys')).toHaveCount(0)
  })

  test('returns from management to the page it was opened from', async ({
    page,
  }) => {
    await connectLocalVault(page)

    // The vault's own pages open from its panel beside the card.
    await openOpenVaultPanel(page)
    await page.getByTestId('vault-panel-import').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(
      page
        .getByTestId('keyring-card-vault')
        .getByTestId('import-category-managers'),
    ).toBeVisible()
    await page.getByTestId('dashboard-import-back').click()
    await expect(page.getByTestId('vault-panel-import')).toBeFocused()
    await expect(page.getByTestId('keyrings-workspace')).toBeVisible()

    await openKeyringsPage(page)
    await page.getByTestId('keyring-overview-toggle').first().click()
    await expect(page).toHaveURL(/\/identity$/)
    await expect(page.getByTestId('keyring-overview')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('keyring-overview-toggle').first().click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(page.getByTestId('keyrings-workspace')).toBeVisible()
  })

  test('leaves an active secret draft cleanly before opening header access', async ({
    page,
  }) => {
    await connectLocalVault(page)
    const addSecret = page.getByTestId('add-secret-btn')
    await expect(addSecret).toHaveCSS('border-radius', '6px')
    await addSecret.click()
    // The add form has no back of its own: the vault header's Back leaves it.
    await expect(page.getByTestId('add-secret-back-btn')).toHaveCount(0)
    const back = page.getByTestId('page-bar-back')
    await expect(back).toHaveAccessibleName('Back to vault')
    await back.click()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await page.getByTestId('add-secret-btn').click()
    await page.getByTestId('item-type-login').click()
    await page.getByTestId('secret-label').fill('Unsaved draft')
    await page.getByTestId('login-username').fill('draft@example.com')
    await expect(page.getByTestId('authenticated-shell')).toHaveClass(
      /authenticated-shell-editor/,
    )

    await openKeysPage(page)
    await expect(page.getByTestId('keyring-keys')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('keyring-page-back').click()
    await openVaultPage(page)

    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('add-secret-panel')).toHaveCount(0)
    await expect(page.getByTestId('authenticated-shell')).not.toHaveClass(
      /authenticated-shell-editor/,
    )
    await expect(page.getByTestId('secret-label')).toHaveCount(0)
    await expect(page.getByTestId('login-username')).toHaveCount(0)
  })

  test('applies a direct workspace route after authentication', async ({
    page,
  }) => {
    await connectLocalVault(page)
    await page.goto('/onboard?sensitive=discarded#private-state')
    await authorizeDeviceProtection(page)

    await expect(page.getByTestId('add-device-page')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/identity\/devices\/add$/)
    expect(new URL(page.url()).search).toBe('')
    expect(new URL(page.url()).hash).toBe('')

    await openVaultPage(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page).toHaveURL(/\/vault$/)
  })
})
