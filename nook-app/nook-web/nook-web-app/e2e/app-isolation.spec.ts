import { checkSetupBack } from './helpers/setup-back'
import type { Locator } from '@playwright/test'
import type { NookFailure } from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { expect, test } from './fixtures'
import {
  checkSetupFocus,
  checkSetupIcon,
  checkSetupPrimary,
} from './helpers/setup-primary'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  checkDiagramCaptions,
  checkCloudPreview,
  checkPasswordlessHeading,
  checkWelcomePrinciples,
  checkWelcomeActionBar,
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
      enLocale.first_run.open_vault,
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
  await expect(more).toHaveAccessibleName(enLocale.settings.more_options)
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

async function checkWelcomePanel(panel: Locator, name: string) {
  await expect(panel).toHaveRole('region')
  await expect(panel).toHaveAccessibleName(name)
  const heading = panel.getByRole('heading', { name, level: 2 })
  await expect(heading).toBeFocused()
  await expect(heading).toHaveAttribute('tabindex', '-1')
  await expect(panel.page().getByRole('dialog')).toHaveCount(0)
  await expect(
    panel
      .page()
      .getByTestId(
        /^(welcome-existing-routes|device-protection-options)-(backdrop|close)$/,
      ),
  ).toHaveCount(0)
  await expect(
    panel.page().getByTestId('device-protection-setup-btn'),
  ).toHaveCount(0)
  await expect(panel.page().getByTestId('welcome-action-bar')).toHaveCount(0)
  const back = panel.getByRole('button', {
    name: enLocale.common.back,
    exact: true,
  })
  await checkSetupBack(back, heading)
  await expect(panel.page().getByTestId('welcome-passwordless')).toBeHidden()
  await expect(panel.getByRole('button')).toHaveCount(3)
  return back
}

async function checkKeyboardFocus(button: Locator) {
  await expect(button).toBeFocused()
  await expect(button).toHaveCSS('outline-style', 'solid')
  await expect(button).toHaveCSS('outline-width', '2px')
}

async function checkCards(
  first: Locator,
  second: Locator,
  descriptions: [string, string],
) {
  for (const [card, hint] of [
    [first, descriptions[0]],
    [second, descriptions[1]],
  ] as const) {
    await expect(card).toHaveCSS('border-width', '0px')
    await expect(card).toHaveAccessibleDescription(hint)
    await expect(card.getByText(hint, { exact: true })).toBeVisible()
  }
  expect((await bounds(first)).bottom).toBeLessThan((await bounds(second)).top)
}

test('shows the phone diagram above the title, primary action and action bar', async ({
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
  const launchers = welcome.getByTestId('welcome-action-bar')
  const routes = welcome
    .getByTestId('setup-actions')
    .getByTestId('welcome-existing-routes')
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
  await checkSetupPrimary(create)
  await checkSetupIcon(create)
  await expect(returning).toHaveCSS('border-radius', '4px')
  await expect(toggle).toHaveCSS('border-radius', '4px')
  const switchTrack = cloud.locator('.toggle')
  const rounded = await switchTrack.evaluate((track) => {
    const radius = Number.parseFloat(
      getComputedStyle(track).borderTopLeftRadius,
    )
    return radius >= track.getBoundingClientRect().height / 2
  })
  expect(rounded).toBe(true)
  await checkWelcomeActionBar(welcome, enLocale.first_run)
  await expect(page.getByTestId('site-footer')).toHaveCount(0)
  const bottomGap = 956 - frame.bottom
  expect(bottomGap).toBeGreaterThanOrEqual(0)
  expect(bottomGap).toBeLessThanOrEqual(32)
  expect(primary.right - primary.left).toBeGreaterThan(440 * 0.8)

  await expect(pin).toBeHidden()
  await toggle.press('Enter')
  const panel = actions.getByTestId('device-protection-options')
  const setupBack = await checkWelcomePanel(
    panel,
    enLocale.first_run.set_up_new_vault,
  )
  await expect(pin).toBeVisible()
  await expect(diagram).toBeVisible()
  await expect(title).toHaveCSS('width', '1px')
  const saved = panel.getByTestId('device-protection-use-existing-choice')
  await expect(saved).toHaveAccessibleName(
    enLocale.device_protection.existing_passkey_alternative_action,
  )
  await checkCards(saved, pin, [
    enLocale.first_run.existing_passkey_hint,
    enLocale.first_run.word_pin_hint,
  ])
  await expect(
    panel.getByTestId('device-protection-settings-toggle'),
  ).toHaveCount(0)
  await page.keyboard.press('Shift+Tab')
  await expect(setupBack).toBeFocused()
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(saved)
  await expect(pin).toBeInViewport({ ratio: 1 })
  await setupBack.press('Enter')
  await expect(panel).toBeHidden()
  await expect(toggle).toBeFocused()

  await checkCloudPreview(diagram)
  await cloud.press('Tab')
  await checkSetupFocus(create)
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(returning)
  const header = page.locator('.app-header:visible')
  const headerTop = (await bounds(header)).top
  await returning.press('Space')
  const routesBack = await checkWelcomePanel(
    routes,
    enLocale.first_run.open_your_vault,
  )
  await expect(diagram).toBeVisible()
  await expect(title).toHaveCSS('width', '1px')
  const invite = routes.getByTestId('login-join-keyring-btn')
  const recover = routes.getByTestId('login-connect-storage-btn')
  await checkCards(invite, recover, [
    enLocale.first_run.invitation_hint,
    enLocale.first_run.backup_hint,
  ])
  await page.keyboard.press('Shift+Tab')
  await expect(routesBack).toBeFocused()
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(invite)
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(recover)
  await expect(recover).toBeInViewport({ ratio: 1 })
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Shift+Tab')
  await expect(routesBack).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(cloud).toBeFocused()
  await page.keyboard.press('Tab')
  await routesBack.press('Enter')
  await expect(routes).toBeHidden()
  await expect(returning).toBeFocused()
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(toggle)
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
  await checkSetupPrimary(create)
  await checkSetupIcon(create)
  await expect(page.getByTestId('site-footer')).toBeVisible()
  await checkPasswordlessHeading(welcome, enLocale.first_run)
  await expect(cloud).toBeFocused()
  await checkWelcomeActionBar(welcome, enLocale.first_run)
  for (const [launcher, panelLocator, name] of [
    [returning, routes, enLocale.first_run.open_your_vault],
    [toggle, panel, enLocale.first_run.set_up_new_vault],
  ] as const) {
    await launcher.press('Enter')
    const back = await checkWelcomePanel(panelLocator, name)
    await expect(title).toHaveCSS('width', '1px')
    await expect(cloud).toBeVisible()
    await back.click()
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
  expect((await bounds(diagram)).left).toBeCloseTo(
    (await bounds(actions)).left,
    0,
  )
  const middle = ({ left, right }: { left: number; right: number }) =>
    (left + right) / 2
  // Each place centres its art over its caption, the cloud holds the
  // centreline, and both links span the same distance to it.
  const places = [
    [device.getByRole('img'), device.locator('.location-label')],
    [cloud.locator('.symbol'), cloud.locator('.location-label')],
    [others.getByRole('img'), others.locator('.location-label')],
  ] as const
  const links = diagram.locator('.connector')
  await expect(links).toHaveCount(2)
  for (const width of [320, 360, 390, 430, 639]) {
    await page.setViewportSize({ width, height: 844 })
    const edges = await bounds(launchers)
    expect(middle(await bounds(cloud))).toBeCloseTo(width / 2, 0)
    for (const [art, label] of places) {
      const [icon, caption] = await Promise.all([bounds(art), bounds(label)])
      expect(Math.abs(middle(icon) - middle(caption))).toBeLessThanOrEqual(1)
      for (const box of [icon, caption]) {
        expect(box.left).toBeGreaterThanOrEqual(edges.left - 0.5)
        expect(box.right).toBeLessThanOrEqual(edges.right + 0.5)
      }
    }
    const [before, after] = await Promise.all([
      bounds(links.first()),
      bounds(links.last()),
    ])
    expect(before.right - before.left).toBeGreaterThan(16)
    expect(after.right - after.left).toBeCloseTo(before.right - before.left, 0)
    const overflow = await diagram.evaluate((figure) =>
      [figure, ...figure.querySelectorAll('.locations')].map(
        (element) => element.scrollWidth - element.clientWidth,
      ),
    )
    expect(overflow).toEqual([0, 0])
  }
})

test('groups phone onboarding links and settings in one dismissible menu', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
  await page.setViewportSize({ width: 390, height: 844 })
  const header = page.locator('.app-header:visible')
  const trigger = header.getByRole('button', {
    name: enLocale.settings.more_options,
    exact: true,
  })
  const menu = header.getByTestId('header-mobile-tools')
  const setup = page.getByTestId('welcome-action-bar').getByRole('button', {
    name: enLocale.first_run.more_setup_options,
    exact: true,
  })
  const panel = page.getByTestId('device-protection-options')
  await expect(trigger).toHaveAttribute('aria-controls', 'header-mobile-tools')
  await expect(page.getByTestId('keyring-more-options')).toBeHidden()
  await trigger.press('Enter')
  await expect(panel).toBeHidden()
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
  await header.click({ position: { x: 4, y: 4 } })
  await expect(menu).toBeHidden()
  await setup.press('Enter')
  await expect(panel).toHaveAccessibleName(enLocale.first_run.set_up_new_vault)
  await expect(menu).toBeHidden()
  await panel.getByRole('button', { name: enLocale.common.back }).click()
  await expect(setup).toBeFocused()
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
