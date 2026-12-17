import type { Locator } from '@playwright/test'
import type { NookFailure } from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { expect, test } from './fixtures'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  checkDiagramCaptions,
  checkCloudPreview,
  checkPasswordlessHeading,
  checkWelcomePrinciples,
} from './helpers/setup-diagram'
import {
  createLocalVaultOnLogin,
  openReturningVaultRoutes,
  UI_TIMEOUT_MS,
  waitForVaultAppMount,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
} from './helpers'
import { installMockPasskeyRuntime } from './passkey-mock'

const SIMPLE_APP_URL = (
  process.env.VITE_SIMPLE_APP_URL?.trim() || 'https://simple.nokey.sh'
).replace(/\/+$/, '')

type RejectedPairingRuntime = {
  sendMessage(
    extensionId: string,
    message: { readonly type: string },
    callback: (response: { readonly ok: false }) => void,
  ): void
}

test.beforeEach(async ({ page }) => {
  await page.goto('/')
  await waitForVaultAppMount(page)
  await expect(page.getByTestId('login-create-vault-chooser')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(page.getByTestId('migrate-legacy-vaults-link')).toHaveCount(0)
})

test('exposes only the project capability and rejects the opposite vault type', async ({
  page,
}, testInfo) => {
  const isSimple = testInfo.project.name === 'simple-isolation'
  const expectedKind = isSimple ? 'simple' : 'sentinel'
  await expect(page.locator('meta[name="nook-app-kind"]')).toHaveAttribute(
    'content',
    expectedKind,
  )
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as Window & { __nookConfiguredVaultApplication?: string })
            .__nookConfiguredVaultApplication,
      ),
    )
    .toBe(expectedKind)

  if (isSimple) {
    // Simple introduces the local password manager before setup.
    await expect(page.getByTestId('first-vault-start')).toBeVisible()
    await expect(page.getByTestId('get-started-path-chooser')).toHaveCount(0)
    await expect(page.getByTestId('get-started-path-sentinel')).toHaveCount(0)
    await expect(page.getByTestId('login-connect-storage-btn')).toHaveCount(0)
    await expect(page.getByTestId('welcome-returning')).toHaveAccessibleName(
      enLocale.first_run.already_have_vault,
    )
    await expect(
      page.getByTestId('device-protection-word-pin-choice'),
    ).toBeHidden()
    await expect(page.getByTestId('sentinel-dashboard-choice')).toHaveCount(0)
    await expect(page.getByTestId('sibling-vault-app-link')).toHaveCount(0)
    await expect(page.getByTestId('device-protection-setup-btn')).toBeVisible()
  } else {
    await expect(page.getByTestId('get-started-path-chooser')).toBeVisible()
    await expect(page.getByTestId('get-started-path-simple')).toHaveCount(0)
    await expect(page.getByTestId('get-started-path-sentinel')).toBeVisible()
    await expect(page.getByTestId('login-connect-storage-btn')).toContainText(
      'Recover from a sync provider',
    )
    await expect(page.getByTestId('create-vault-wizard-create')).toHaveCount(0)
    await expect(page.getByTestId('sibling-vault-app-link')).toHaveAttribute(
      'href',
      `${SIMPLE_APP_URL}/`,
    )
    await page.getByTestId('get-started-path-sentinel').click()
    await expect(page.getByTestId('sentinel-dashboard-choice')).toBeVisible()
  }

  const error = await page.evaluate((simpleApp) => {
    const vault = window.__nookVault
    if (!vault) return 'Vault debug hooks are unavailable'
    const admission = vault.admitManager()
    if (admission.isErr()) return admission.error.translationKey
    const manager = admission.value
    const current = manager.vaultArchitecture
    const Architecture = window.__nookVaultArchitecture
    if (!Architecture) {
      current.free()
      return 'Vault architecture factory is unavailable'
    }
    const sentinelFactory = Architecture.sentinel
    const simpleFactory = Architecture.simple
    const oppositeArchitecture = simpleApp
      ? sentinelFactory(current.device_mode, current.replication_type, 2, 3, 0)
      : simpleFactory(current.device_mode, current.replication_type)
    try {
      manager.set_vault_architecture(oppositeArchitecture)
      return ''
    } catch (caught) {
      if (!(caught instanceof Error)) return false
      return { name: caught.name, cause: caught.cause }
    } finally {
      oppositeArchitecture.free()
      current.free()
    }
  }, isSimple)
  const cause: NookFailure = {
    kind: 'validation',
    detail: 'vaultApplicationTypeMismatch',
  }
  expect(error).toEqual({ name: 'NookFailure', cause })
})

const bounds = (locator: Locator) =>
  locator.evaluate((element) => {
    const { left, right, top, bottom } = element.getBoundingClientRect()
    return {
      left,
      right,
      top: top + window.scrollY,
      bottom: bottom + window.scrollY,
    }
  })

test('opens and dismisses the onboarding options popover on desktop', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
  const welcome = page.getByTestId('first-vault-start')
  const hub = page.getByTestId('keyrings-hub')
  const more = hub.getByTestId('keyring-more-options')
  const popover = hub.getByTestId('keyring-options-popover')
  const versions = popover.getByTestId('dashboard-nook-versions')
  const cleanup = popover.getByTestId('delete-local-vault-confirm')
  const status = page.getByTestId('vault-status-bar')
  await expect(more).toHaveAccessibleName('More options')
  await expect(more).toHaveText('')
  await expect(status).toBeVisible()
  for (const width of [1280, 1024]) {
    await page.setViewportSize({ width, height: 844 })
    await expect(popover).toBeHidden()
    const [panel, trigger, title, help, footer] = await Promise.all([
      bounds(welcome),
      bounds(more),
      bounds(
        welcome.getByRole('heading', { name: 'Keys, not accounts', level: 1 }),
      ),
      bounds(welcome.getByRole('button', { name: 'How Nook works' })),
      bounds(status),
    ])
    expect(trigger.right).toBeCloseTo(panel.right, 0)
    expect(title.right).toBeLessThanOrEqual(help.left)
    expect(help.right).toBeLessThanOrEqual(trigger.left)
    const triggerCenter = (trigger.top + trigger.bottom) / 2
    for (const neighbor of [title, help]) {
      const center = (neighbor.top + neighbor.bottom) / 2
      expect(Math.abs(center - triggerCenter)).toBeLessThan(
        (neighbor.bottom - neighbor.top) / 8,
      )
    }
    await more.press('Enter')
    await expect(popover).toBeVisible()
    await expect(cleanup).toHaveAccessibleName('Delete all local data')
    const version = versions.getByTestId('keyring-options-version')
    await expect(version).toHaveText(/\S/)
    const [menu, label, build, erase] = await Promise.all([
      bounds(popover),
      bounds(versions.getByText('Nook versions', { exact: true })),
      bounds(version),
      bounds(cleanup),
    ])
    expect(menu.right).toBeCloseTo(trigger.right, 0)
    expect(menu.top).toBeGreaterThanOrEqual(trigger.bottom)
    expect(menu.left).toBeGreaterThanOrEqual(panel.left)
    expect(build.left).toBeGreaterThanOrEqual(label.right)
    expect(erase.top).toBeGreaterThanOrEqual(label.bottom)
    expect(await bounds(status)).toEqual(footer)
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width)
    await versions.focus()
    await page.keyboard.press('Escape')
    await expect(popover).toBeHidden()
    await expect(more).toBeFocused()
    await more.click()
    await status.click()
    await expect(popover).toBeHidden()
  }
  await openReturningVaultRoutes(page)
})

async function checkWelcomeLauncher(button: Locator, label: string) {
  await expect(button).toHaveAccessibleName(label)
  await expect(button).toHaveCSS('border-radius', '0px')
  await expect(button).toHaveCSS('text-align', /^(left|start)$/)
  await expect(button).toHaveAttribute('aria-haspopup', 'dialog')
  const icons = button.locator('svg')
  await expect(icons).toHaveCount(2)
  const [row, icon, text, chevron] = await Promise.all([
    bounds(button),
    bounds(icons.first()),
    bounds(button.getByText(label, { exact: true })),
    bounds(icons.last()),
  ])
  expect(row.bottom - row.top).toBe(52)
  expect(icon.right - icon.left).toBe(20)
  expect(icon.bottom - icon.top).toBe(20)
  expect(icon.left - row.left).toBe(16)
  expect(text.left - icon.right).toBe(12)
  expect(row.right - chevron.right).toBe(16)
  expect(text.right).toBeLessThanOrEqual(chevron.left)
  return row
}

const viewportBounds = (dialog: Locator) =>
  dialog.evaluate((node) => {
    const { bottom, left, right, top } = node.getBoundingClientRect()
    return { bottom, left, right, top }
  })

async function checkPhoneSheet(dialog: Locator, name: string) {
  await expect(dialog).toHaveRole('dialog')
  await expect(dialog).toHaveAccessibleName(name)
  await expect(dialog.getByRole('heading', { name })).toBeVisible()
  await expect(dialog).toHaveCSS('border-radius', '0px')
  await expect(dialog).toHaveCSS('overflow-y', 'auto')
  const id = await dialog.evaluate((element) => element.id)
  const backdrop = dialog.page().getByTestId(id + '-backdrop')
  await expect(backdrop).toBeVisible()
  await expect(backdrop).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
  const close = dialog.getByTestId(id + '-close')
  await expect(close).toHaveAccessibleName(enLocale.login.new_vault.close)
  await expect(close).toBeInViewport({ ratio: 1 })
  await expect(close.locator('svg')).toBeVisible()
  await expect(dialog.getByRole('button').last()).toBeInViewport({ ratio: 1 })
  const box = await viewportBounds(dialog)
  expect(box.bottom).toBe(956)
  expect(box.left).toBe(0)
  expect(box.right).toBe(440)
  expect(box.top).toBeGreaterThan(0)
}

async function checkInsetFocus(button: Locator) {
  await expect(button).toBeFocused()
  await expect(button).toHaveCSS('outline-style', 'solid')
  await expect(button).toHaveCSS('outline-width', '2px')
  await expect(button).toHaveCSS('outline-offset', '-2px')
  await expect(button).toHaveCSS('box-shadow', 'none')
}

test('shows the interactive phone diagram above the title and stacked actions', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
  await page.setViewportSize({ width: 440, height: 956 })
  const welcome = page.getByTestId('first-vault-start')
  const diagram = welcome.getByTestId('welcome-diagram')
  const caption = welcome.getByTestId('welcome-principles')
  const explanation = welcome.getByTestId('welcome-explanation')
  const title = welcome.getByRole('heading', { level: 1 })
  const help = welcome.getByTestId('welcome-how-it-works')
  const create = welcome.getByTestId('device-protection-setup-btn')
  const toggle = welcome.getByTestId('device-protection-options-toggle')
  const launchers = welcome.getByTestId('welcome-accordion')
  const routes = page.getByTestId('welcome-existing-routes')
  const returning = welcome.getByTestId('welcome-returning')
  const pin = page.getByTestId('device-protection-word-pin-choice')
  const guide = enLocale.first_run.guide
  const device = diagram.locator('.location.source')
  const cloud = diagram.getByRole('switch')
  const others = diagram.locator('.location.destination')
  await expect(
    page.locator('.app-header:visible').getByTestId('nook-logo'),
  ).toBeVisible()
  await expect(welcome.getByTestId('nook-logo')).toHaveCount(0)
  await checkWelcomePrinciples(welcome, enLocale.first_run)
  await expect(create).toHaveAccessibleDescription(
    enLocale.first_run.passwordless_description,
  )
  await expect(help).toHaveCount(0)
  await expect(explanation).toHaveCount(0)
  await checkDiagramCaptions(diagram, guide)
  const [source, sync, destination, heading, captionBox, primary, frame] =
    await Promise.all([
      bounds(device),
      bounds(cloud),
      bounds(others),
      bounds(title),
      bounds(caption),
      bounds(create),
      bounds(launchers),
    ])
  const art = await bounds(diagram)
  const gap =
    source.top - (await bounds(page.locator('.app-header:visible'))).bottom
  expect(gap).toBeGreaterThanOrEqual(24)
  expect(gap).toBeLessThanOrEqual(32)
  const actions = welcome.getByTestId('setup-actions')
  const actionBox = await bounds(actions)
  expect(art.left).toBeCloseTo(actionBox.left, 0)
  expect(art.right).toBeCloseTo(actionBox.right, 0)
  const series = await bounds(others.getByRole('img'))
  expect(series.right - series.left).toBeGreaterThan(110)
  expect(series.right).toBeCloseTo(art.right, 0)
  for (const box of [art, captionBox, primary, frame]) {
    expect((box.left + box.right) / 2).toBeCloseTo(220, 0)
  }
  expect(source.right).toBeLessThanOrEqual(sync.left)
  expect(sync.right).toBeLessThanOrEqual(destination.left)
  for (const control of [source, sync, destination]) {
    expect(control.bottom).toBeLessThanOrEqual(heading.top)
    expect(control.right - control.left).toBeGreaterThanOrEqual(44)
  }
  expect(heading.bottom).toBeLessThanOrEqual(captionBox.top)
  const passwordless = welcome.getByTestId('welcome-passwordless')
  const shared = await bounds(passwordless)
  expect(heading.left).toBeCloseTo(captionBox.left, 0)
  await expect(title).toHaveCSS('text-align', /^(left|start)$/)
  expect(captionBox.bottom).toBeLessThan(primary.top)
  expect(primary.bottom - primary.top).toBe(56)
  expect(frame.top - primary.bottom).toBe(16)
  expect(frame.left).toBe(primary.left)
  expect(frame.right).toBe(primary.right)
  await expect(create).toHaveText(enLocale.first_run.create_my_vault)
  const lines = await create.evaluate((button) => {
    const walker = document.createTreeWalker(button, NodeFilter.SHOW_TEXT)
    const range = document.createRange()
    const tops = new Set<number>()
    while (walker.nextNode()) {
      if (!walker.currentNode.textContent?.trim()) continue
      range.selectNodeContents(walker.currentNode)
      for (const rect of range.getClientRects()) tops.add(rect.top)
    }
    return tops.size
  })
  expect(lines).toBe(1)
  await expect(create.locator('svg')).toHaveCount(1)
  await expect(create).toHaveCSS('border-radius', '0px')
  await expect(launchers).toHaveCSS('border-radius', '0px')
  await expect(launchers).toHaveCSS('border-width', '1px')
  await expect(launchers).toHaveCSS('border-style', 'solid')
  const first = await checkWelcomeLauncher(
    returning,
    enLocale.first_run.already_have_vault,
  )
  const second = await checkWelcomeLauncher(
    toggle,
    enLocale.first_run.other_setup_options,
  )
  expect(first.top - frame.top).toBe(1)
  expect(second.top).toBe(first.bottom)
  await expect(returning).toHaveCSS('border-bottom-width', '1px')
  expect(frame.bottom - second.bottom).toBe(1)
  for (const row of [first, second]) {
    expect(row.left - frame.left).toBe(1)
    expect(frame.right - row.right).toBe(1)
  }
  await expect(page.getByTestId('site-footer')).toHaveCount(0)
  const bottomGap = 956 - frame.bottom
  expect(bottomGap).toBeGreaterThanOrEqual(0)
  expect(bottomGap).toBeLessThanOrEqual(32)
  expect(primary.right - primary.left).toBeGreaterThan(440 * 0.8)

  await expect(pin).toBeHidden()
  await toggle.press('Enter')
  const panel = page.getByTestId('device-protection-options')
  await checkPhoneSheet(panel, enLocale.first_run.other_setup_options)
  await expect(pin).toBeVisible()
  expect(await bounds(launchers)).toEqual(frame)
  expect(await bounds(create)).toEqual(primary)
  const saved = panel.getByTestId('device-protection-use-existing-choice')
  await expect(saved).toHaveAccessibleName(
    enLocale.device_protection.existing_passkey_alternative_action,
  )
  await expect(saved).toHaveAccessibleDescription(
    enLocale.first_run.existing_passkey_hint,
  )
  await expect(
    saved.getByText(enLocale.first_run.existing_passkey_hint),
  ).toBeVisible()
  expect((await bounds(saved)).bottom).toBeLessThanOrEqual(
    (await bounds(pin)).top,
  )
  await expect(
    panel.getByTestId('device-protection-settings-toggle'),
  ).toHaveCount(0)
  await expect(saved).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(panel).toBeHidden()
  await expect(toggle).toBeFocused()

  await checkCloudPreview(diagram)
  await cloud.press('Tab')
  await expect(create).toBeFocused()
  await page.keyboard.press('Tab')
  await checkInsetFocus(returning)
  const header = page.locator('.app-header:visible')
  const headerTop = (await bounds(header)).top
  await returning.press('Space')
  await checkPhoneSheet(routes, enLocale.first_run.already_have_vault)
  expect(await bounds(launchers)).toEqual(frame)
  expect(await bounds(create)).toEqual(primary)
  const invite = routes.getByTestId('login-join-keyring-btn')
  const recover = routes.getByTestId('login-connect-storage-btn')
  const close = routes.getByTestId('welcome-existing-routes-close')
  await expect(invite).toBeFocused()
  for (const target of [recover, close, invite]) {
    await page.keyboard.press('Tab')
    await expect(target).toBeFocused()
  }
  await page.keyboard.press('Shift+Tab')
  await expect(close).toBeFocused()
  await close.press('Enter')
  await expect(routes).toBeHidden()
  await expect(returning).toBeFocused()
  await page.keyboard.press('Tab')
  await checkInsetFocus(toggle)
  await page.keyboard.press('Shift+Tab')
  await checkWelcomePrinciples(welcome, enLocale.first_run)
  expect((await bounds(passwordless)).top).toBe(shared.top)
  expect((await bounds(header)).top).toBe(headerTop)
  expect((await bounds(cloud)).top).toBe(sync.top)
  expect((await bounds(title)).top).toBe(heading.top)
  await expect(returning).toBeFocused()
  await expect(create).toBeVisible()
  expect((await bounds(create)).top).toBe(primary.top)
  await cloud.focus()
  await page.setViewportSize({ width: 1280, height: 800 })
  await expect(help).toHaveAccessibleName(enLocale.first_run.how_it_works)
  await expect(caption).toHaveCount(0)
  await expect(page.getByTestId('site-footer')).toBeVisible()
  await checkPasswordlessHeading(welcome, enLocale.first_run)
  await expect(cloud).toBeFocused()
  for (const [launcher, dialog] of [
    [returning, routes],
    [toggle, panel],
  ] as const) {
    await launcher.press('Enter')
    await expect(dialog).toBeVisible()
    const box = await viewportBounds(dialog)
    expect((box.left + box.right) / 2).toBeCloseTo(640, 0)
    expect((box.top + box.bottom) / 2).toBeCloseTo(400, 0)
    expect(box.right - box.left).toBeLessThanOrEqual(416)
    await page.keyboard.press('Escape')
    await expect(launcher).toBeFocused()
  }
  await checkPasswordlessHeading(welcome, enLocale.first_run)
  await expect(create).toBeVisible()
  expect((await bounds(cloud)).top).toBeGreaterThanOrEqual(
    (await bounds(title)).bottom,
  )
  await expect(help).toHaveAttribute('aria-expanded', 'false')
  await help.press('Enter')
  await expect(help).toHaveAttribute('aria-expanded', 'true')
  await expect(explanation).toBeVisible()
  await expect(cloud).toBeVisible()
  await help.press('Space')
  await expect(help).toBeFocused()
  await expect(explanation).toBeHidden()
  await page.setViewportSize({ width: 390, height: 844 })
  await expect(help).toHaveCount(0)
  await expect(title).toBeVisible()
  await expect(title).toBeFocused()

  await page.setViewportSize({ width: 1280, height: 800 })
  await expect(help).toBeVisible()
  for (const name of [guide.my_device, guide.another_device]) {
    const trigger = diagram.getByRole('button', { name })
    await trigger.press('Enter')
    const close = diagram.getByRole('button', { name: guide.detail_close })
    await expect(close).toBeVisible()
    if (name === guide.my_device) await close.focus()
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(cloud).toBeFocused()
    await expect(close).toHaveCount(0)
    await page.setViewportSize({ width: 1280, height: 800 })
    await expect(trigger).toHaveAttribute('aria-expanded', 'false')
  }
  await cloud.focus()
  await page.setViewportSize({ width: 390, height: 844 })
  await expect(caption).toBeVisible()
  await expect(help).toHaveCount(0)
  await expect(cloud).toBeFocused()
  expect((await bounds(diagram)).left).toBeCloseTo((await bounds(actions)).left, 0)
  for (const width of [320, 390, 440, 500, 639]) {
    await page.setViewportSize({ width, height: 844 })
    const edges = await bounds(actions.locator('.selector'))
    const leftDevice = await bounds(device.getByRole('img'))
    const rightDevice = await bounds(others.locator('.additional svg'))
    expect(leftDevice.left).toBeCloseTo(edges.left, 0)
    expect(rightDevice.right).toBeCloseTo(edges.right, 0)
    expect((await bounds(device.locator('.location-label'))).left).toBeCloseTo(edges.left, 0)
    expect((await bounds(others.locator('.location-label'))).right).toBeCloseTo(edges.right, 0)
    const center = await bounds(cloud)
    expect((center.left + center.right) / 2).toBeCloseTo(width / 2, 0)
    const links = diagram.locator('.connector')
    await expect(links).toHaveCount(2)
    for (const link of await links.all()) {
      const { left, right } = await bounds(link)
      expect(right - left).toBeGreaterThan(16)
    }
  }
})

test('groups phone onboarding links and settings in one dismissible menu', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
  await page.setViewportSize({ width: 390, height: 844 })
  const trigger = page.getByTestId('header-mobile-tools-btn')
  const menu = page.getByTestId('header-mobile-tools')
  await expect(trigger).toHaveAccessibleName(enLocale.settings.more_options)
  await expect(page.getByTestId('keyring-more-options')).toBeHidden()
  await trigger.press('Enter')
  for (const id of [
    'header-language-select',
    'header-mobile-theme-toggle-btn',
    'header-mobile-help-open-btn',
    'dashboard-nook-versions',
    'keyring-app-logs',
    'delete-local-vault-confirm',
  ]) {
    await expect(menu.getByTestId(id)).toBeInViewport({ ratio: 1 })
  }
  for (const [id, href] of Object.entries({
    about: '/',
    privacy: '/privacy.html',
    terms: '/terms.html',
    github: 'https://github.com/meta-secret/nook',
  })) {
    const link = menu.getByTestId('footer-' + id + '-link')
    await expect(link).toHaveAttribute('href', href)
    await link.scrollIntoViewIfNeeded()
    await expect(link).toBeInViewport({ ratio: 1 })
  }
  await menu.getByTestId('footer-github-link').press('Escape')
  await expect(menu).toBeHidden()
  await expect(trigger).toBeFocused()
  await trigger.click()
  await page.locator('.app-header:visible').click({ position: { x: 4, y: 4 } })
  await expect(menu).toBeHidden()
  await openReturningVaultRoutes(page)
})

test('keeps extension routing and local session behavior app-specific', async ({
  page,
  browser,
}, testInfo) => {
  const isSimple = testInfo.project.name === 'simple-isolation'
  const extensionResponse = await page.request.get('/extension-connect')
  expect(extensionResponse.status()).toBe(isSimple ? 200 : 404)

  if (!isSimple) {
    await expect(page.getByTestId('approve-extension-device-btn')).toHaveCount(
      0,
    )
    return
  }

  await createLocalVaultOnLogin(page, 'Isolated Simple vault')
  await expect(page.getByTestId('vault-panel')).toBeVisible()

  const extensionContext = await browser.newContext()
  await extensionContext.addInitScript(installMockPasskeyRuntime)
  const extensionPage = await extensionContext.newPage()
  await extensionPage.goto(new URL(page.url()).origin)
  await waitForVaultAppMount(extensionPage)
  await expect(
    extensionPage.getByTestId('login-create-vault-chooser'),
  ).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await createLocalVaultOnLogin(extensionPage, 'Isolated extension device')
  await expect(extensionPage.getByTestId('vault-panel')).toBeVisible()
  const extensionDevice = await extensionPage.evaluate(async () => {
    const vault = window.__nookVault
    if (!vault)
      return { ok: false as const, error: 'Vault debug hooks are unavailable' }
    const admission = vault.admitManager()
    if (admission.isErr())
      return { ok: false as const, error: admission.error.translationKey }
    const manager = admission.value
    const deviceId = manager.device_id
    const devicePublicKey = manager.device_public_key
    const deviceSigningPublicKey = await manager.device_signing_public_key_js()
    return {
      ok: true as const,
      deviceId,
      devicePublicKey,
      deviceSigningPublicKey,
    }
  })
  await extensionContext.close()
  if (!extensionDevice.ok) throw new Error(extensionDevice.error)
  await page.getByTestId('header-lock-vault-btn').click()
  await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.goto(
    `/extension-connect?device_id=${extensionDevice.deviceId}&device_public_key=${encodeURIComponent(extensionDevice.devicePublicKey)}&device_signing_public_key=${extensionDevice.deviceSigningPublicKey}&extension_id=test-extension&device_label=Nook%20Extension&scopes=vault-access,password-filling`,
  )
  await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  // The request sits beside the keyring: it names the extension, and its
  // one action unlocks the keyring; the consent then asks to connect in
  // place, with no vault opened.
  const request = page.getByTestId('extension-request-panel')
  await expect(request).toBeVisible()
  await expect(page.getByTestId('extension-request-title')).toContainText(
    'Nook Extension',
  )
  await request.getByTestId('extension-request-unlock').click()
  await expect(page.getByTestId('extension-connect-consent')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.evaluate(() => {
    const runtime: RejectedPairingRuntime = {
      sendMessage: (
        _extensionId: string,
        _message: { readonly type: string },
        callback: (response: { readonly ok: false }) => void,
      ) => callback({ ok: false }),
    }
    Object.defineProperty(globalThis, 'chrome', {
      configurable: true,
      value: { runtime },
    })
  })
  await page.getByTestId('approve-extension-device-btn').click()
  await expect(
    page.getByTestId('extension-connect-consent').getByRole('alert'),
  ).toContainText('The extension did not accept the keyring.')
  await expect(page.getByTestId('extension-connect-approved')).toBeVisible()
  // Approval opened no vault: the keyring locks from its card.
  await expect(page.getByTestId('authenticated-shell')).toHaveCount(0)
  await page.getByTestId('keyring-lock').click()
  await expect(page.getByTestId('keyring-vault-row').first()).toBeVisible()
})

test('opens keyring recovery without starting creation', async ({
  page,
}, testInfo) => {
  const expectedKind =
    testInfo.project.name === 'simple-isolation' ? 'simple' : 'sentinel'

  if (expectedKind === 'simple') await openReturningVaultRoutes(page)
  await page.getByTestId('login-connect-storage-btn').click()

  await expect(page.locator('meta[name="nook-app-kind"]')).toHaveAttribute(
    'content',
    expectedKind,
  )
  await expect(page.getByTestId('login-provider-setup')).toBeVisible()
  await expect(page.getByTestId('create-vault-wizard-create')).toHaveCount(0)
  await expect(page.getByTestId('sentinel-dashboard-choice')).toHaveCount(0)
  await expect(page.getByTestId('login-create-vault-chooser')).toHaveCount(0)
  await expect(page.getByTestId('login-back-to-get-started')).toBeVisible()
})
