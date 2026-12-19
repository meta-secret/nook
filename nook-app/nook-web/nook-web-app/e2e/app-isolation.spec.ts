import {
  checkMobileChoicePage,
  checkLockedVaultOptions,
  checkLockedVaultPicker,
  checkOpenVaultOptions,
} from './helpers/mobile-vault-options'
import { checkSetupBack } from './helpers/setup-back'
import type { Locator, Page } from '@playwright/test'
import type { NookFailure } from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { expect, test } from './fixtures'
import {
  checkSetupFocus,
  checkSetupIcon,
  checkSetupPrimary,
} from './helpers/setup-primary'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  checkDesktopSetup,
  checkDiagramCaptions,
  checkCloudPreview,
  checkFlushDiagram,
  DeviceCaptionLines,
  checkPasswordlessHeading,
  checkWelcomePrinciples,
  checkWelcomeActionBar,
} from './helpers/setup-diagram'
import {
  createLocalVaultOnLogin,
  saveApiKeyInVault,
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
      page.getByTestId('device-protection-device-passphrase-choice'),
    ).toBeVisible()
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
  const header = page.locator('.app-header:visible')
  const more = welcome.getByTestId('keyring-more-options')
  const popover = welcome.getByTestId('keyring-options-popover')
  const versions = popover.getByTestId('dashboard-nook-versions')
  const cleanup = popover.getByTestId('delete-local-vault-button')
  const status = page.getByTestId('vault-status-bar')
  await expect(more).toHaveAccessibleName(enLocale.settings.more_options)
  await expect(more).toHaveText('')
  // A quiet status bar with nothing to say renders nothing.
  await expect(status).toHaveCount(0)
  await checkDesktopSetup(
    welcome,
    welcome.getByTestId('device-protection-setup-btn'),
  )
  for (const width of [1280, 1024]) {
    await page.setViewportSize({ width, height: 844 })
    await expect(popover).toBeHidden()
    // The title owns its menu. The app header must not duplicate it.
    const [panel, trigger, art, title] = await Promise.all([
      bounds(welcome),
      bounds(more),
      bounds(welcome.getByTestId('welcome-diagram')),
      bounds(
        welcome.getByRole('heading', { name: 'Keys, not accounts', level: 1 }),
      ),
    ])
    await expect(welcome.getByTestId('welcome-how-it-works')).toHaveCount(0)
    await expect(header.getByTestId('keyring-more-options')).toHaveCount(0)
    expect(trigger.right).toBeCloseTo(panel.right, 0)
    expect(trigger.bottom).toBeLessThanOrEqual(art.top)
    expect(title.bottom).toBeLessThanOrEqual(art.top)
    expect((title.left + title.right) / 2).toBeCloseTo(
      (panel.left + panel.right) / 2,
      0,
    )
    await expect(welcome.getByRole('heading', { level: 1 })).toHaveCSS(
      'text-align',
      'center',
    )
    await more.press('Enter')
    await expect(popover).toBeVisible()
    await expect(cleanup).toHaveAccessibleName(
      enLocale.settings.delete_local_button,
    )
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
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width)
    await checkCleanupCancellation(popover)
    await versions.focus()
    await page.keyboard.press('Escape')
    await expect(popover).toBeHidden()
    await expect(more).toBeFocused()
    await more.click()
    await expect(popover).toBeVisible()
    await welcome
      .getByRole('heading', { name: 'Keys, not accounts', level: 1 })
      .click()
    await expect(popover).toBeHidden()
  }
  await openReturningVaultRoutes(page)
})

async function checkCleanupCancellation(menu: Locator) {
  const trigger = menu.getByTestId('delete-local-vault-button')
  const warning = menu.getByTestId('delete-local-vault-confirmation')
  await expect(warning).toHaveCount(0)
  await trigger.press('Enter')
  await expect(warning).toHaveAccessibleName(
    enLocale.settings.delete_local_confirm,
  )
  await expect(
    warning.getByTestId('delete-local-vault-confirm'),
  ).toHaveAccessibleName(enLocale.settings.delete_local_confirm_button)
  const cancel = warning.getByTestId('delete-local-vault-cancel')
  await expect(cancel).toBeFocused()
  await cancel.press('Enter')
  await expect(warning).toHaveCount(0)
  await expect(trigger).toBeFocused()
}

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
  // Back and three choices; the shared diagram above has its own controls.
  await expect(panel.locator('button:not(figure button)')).toHaveCount(4)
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

test('centers the phone title above the diagram and offers device passphrase directly', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple onboarding')
  await page.setViewportSize({ width: 440, height: 956 })
  const welcome = page.getByTestId('first-vault-start')
  const diagram = welcome.getByTestId('welcome-diagram')
  const caption = welcome.getByTestId('welcome-principles')
  const title = welcome.getByRole('heading', { level: 1 })
  const create = welcome.getByTestId('device-protection-setup-btn')
  const launchers = welcome.getByTestId('welcome-action-bar')
  const routes = welcome
    .getByTestId('setup-actions')
    .getByTestId('welcome-existing-routes')
  const returning = welcome.getByTestId('welcome-returning')
  const pin = page.getByTestId('device-protection-device-passphrase-choice')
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
  await expect(welcome.getByTestId('welcome-how-it-works')).toHaveCount(0)
  await expect(welcome.getByTestId('welcome-explanation')).toHaveCount(0)
  await checkDiagramCaptions(diagram, guide)
  // Switching to the phone layout animates the two flex ancestors of the
  // action dock. Measure the final bottom inset after those transitions.
  await welcome.evaluate(async (element) => {
    const transitions: Promise<Animation>[] = []
    for (
      let parent = element.parentElement;
      parent;
      parent = parent.parentElement
    ) {
      for (const animation of parent.getAnimations()) {
        if (
          animation instanceof CSSTransition &&
          animation.transitionProperty.startsWith('flex-')
        ) {
          transitions.push(animation.finished)
        }
      }
    }
    await Promise.all(transitions)
  })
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
  expect(heading.top).toBeGreaterThanOrEqual(
    (await bounds(page.locator('.app-header:visible'))).bottom,
  )
  expect(heading.bottom).toBeLessThanOrEqual(art.top)
  const actions = welcome.getByTestId('setup-actions')
  const actionBox = await bounds(actions)
  expect(art.left).toBeCloseTo(actionBox.left, 0)
  expect(art.right).toBeCloseTo(actionBox.right, 0)
  const series = await bounds(others.getByRole('img'))
  expect(series.right - series.left).toBeGreaterThan(110)
  // The caption can be wider than the artwork depending on the system font.
  expect(destination.right).toBeCloseTo(art.right, 0)
  expect((series.left + series.right) / 2).toBeCloseTo(
    (destination.left + destination.right) / 2,
    0,
  )
  for (const box of [art, captionBox, primary, frame]) {
    expect((box.left + box.right) / 2).toBeCloseTo(220, 0)
  }
  expect(source.right).toBeLessThanOrEqual(sync.left)
  expect(sync.right).toBeLessThanOrEqual(destination.left)
  for (const control of [source, sync, destination]) {
    expect(control.bottom).toBeLessThanOrEqual(captionBox.top)
    expect(control.right - control.left).toBeGreaterThanOrEqual(44)
  }
  expect(heading.bottom).toBeLessThanOrEqual(captionBox.top)
  const passwordless = welcome.getByTestId('welcome-passwordless')
  const shared = await bounds(passwordless)
  expect((heading.left + heading.right) / 2).toBeCloseTo(220, 0)
  await expect(title).toHaveCSS('text-align', 'center')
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
  await expect(pin).toHaveCSS('border-radius', '4px')
  const switchTrack = cloud.locator('.toggle')
  const rounded = await switchTrack.evaluate((track) => {
    const radius = Number.parseFloat(
      getComputedStyle(track).borderTopLeftRadius,
    )
    return radius >= track.getBoundingClientRect().height / 2
  })
  expect(rounded).toBe(true)
  await checkWelcomeActionBar(welcome, enLocale)
  await expect(page.getByTestId('site-footer')).toHaveCount(0)
  const bottomGap = 956 - frame.bottom
  expect(bottomGap).toBeGreaterThanOrEqual(0)
  expect(bottomGap).toBeLessThanOrEqual(32)
  expect(primary.right - primary.left).toBeGreaterThan(440 * 0.8)

  await expect(pin).toBeInViewport({ ratio: 1 })
  await expect(pin).toHaveAccessibleDescription(
    enLocale.first_run.device_passphrase_tile_hint,
  )
  await expect(
    page.getByTestId('device-protection-use-existing-choice'),
  ).toHaveCount(0)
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
  const saved = routes.getByTestId('device-protection-use-existing-choice')
  await expect(saved).toHaveAccessibleName(
    enLocale.device_protection.existing_passkey_alternative_action,
  )
  const invite = routes.getByTestId('login-join-keyring-btn')
  const recover = routes.getByTestId('login-connect-storage-btn')
  await checkCards(saved, invite, [
    enLocale.first_run.existing_passkey_hint,
    enLocale.first_run.invitation_hint,
  ])
  await checkCards(invite, recover, [
    enLocale.first_run.invitation_hint,
    enLocale.first_run.backup_hint,
  ])
  await page.keyboard.press('Shift+Tab')
  await expect(routesBack).toBeFocused()
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(saved)
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(invite)
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(recover)
  await expect(recover).toBeInViewport({ ratio: 1 })
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Shift+Tab')
  await expect(routesBack).toBeFocused()
  await page.keyboard.press('Shift+Tab')
  await expect(cloud).toHaveCount(0)
  await expect(header.getByTestId('header-mobile-tools-btn')).toBeFocused()
  await page.keyboard.press('Tab')
  await expect(routesBack).toBeFocused()
  await routesBack.press('Enter')
  await expect(routes).toBeHidden()
  await expect(returning).toBeFocused()
  await page.keyboard.press('Tab')
  await checkKeyboardFocus(pin)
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
  // Desktop keeps the phone's principles under the title.
  await expect(caption).toBeVisible()
  await checkSetupPrimary(create)
  await checkSetupIcon(create)
  await expect(page.getByTestId('site-footer')).toBeVisible()
  await checkPasswordlessHeading(welcome, enLocale.first_run)
  await expect(cloud).toBeFocused()
  await checkWelcomeActionBar(welcome, enLocale)
  await returning.press('Enter')
  const desktopBack = await checkWelcomePanel(
    routes,
    enLocale.first_run.open_your_vault,
  )
  await expect(title).toHaveCSS('width', '1px')
  await expect(diagram).toBeVisible()
  await expect(cloud).toHaveCount(0)
  // A nested step has no visible welcome title. The header owns utilities.
  await expect(header.getByTestId('keyring-more-options')).toBeVisible()
  await expect(welcome.getByTestId('keyring-more-options')).toHaveCount(0)
  await desktopBack.click()
  await expect(header.getByTestId('keyring-more-options')).toHaveCount(0)
  await expect(welcome.getByTestId('keyring-more-options')).toBeVisible()
  await expect(returning).toBeFocused()
  await checkPasswordlessHeading(welcome, enLocale.first_run)
  await expect(create).toBeVisible()
  expect((await bounds(title)).bottom).toBeLessThanOrEqual(
    (await bounds(cloud)).top,
  )
  await expect(cloud).toBeVisible()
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
  // Wait for the compact controls to replace the desktop menu and device
  // buttons before measuring captions. Their desktop chevrons have boxes too.
  await expect(header.getByTestId('header-mobile-tools-btn')).toBeVisible()
  await expect(welcome.getByTestId('keyring-more-options')).toHaveCount(0)
  await expect(diagram.getByRole('button')).toHaveCount(0)
  await expect(cloud).toBeFocused()
  expect((await bounds(diagram)).left).toBeCloseTo(
    (await bounds(actions)).left,
    0,
  )
  const middle = ({ left, right }: { left: number; right: number }) =>
    (left + right) / 2
  // The diagram spans the action bar's column with the cloud switch on the
  // page centreline. At 320px "My other devices" wraps between its words.
  for (const width of [320, 360, 390, 430, 639]) {
    await page.setViewportSize({ width, height: 844 })
    expect(middle(await bounds(cloud))).toBeCloseTo(width / 2, 0)
    await checkFlushDiagram(
      diagram,
      await bounds(launchers),
      width < 360 ? DeviceCaptionLines.Wrapping : DeviceCaptionLines.One,
    )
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
    name: enLocale.device_protection.device_passphrase_choice,
    exact: true,
  })
  const cancelPin = page.getByTestId(
    'device-protection-device-passphrase-cancel',
  )
  await expect(trigger).toHaveAttribute('aria-controls', 'header-mobile-tools')
  await expect(page.getByTestId('keyring-more-options')).toBeHidden()
  await trigger.press('Enter')
  await expect(cancelPin).toBeHidden()
  for (const id of [
    'header-language-select',
    'header-mobile-theme-toggle-btn',
    'header-mobile-help-open-btn',
    'dashboard-nook-versions',
    'keyring-app-logs',
    'delete-local-vault-button',
  ]) {
    await expect(menu.getByTestId(id)).toBeInViewport({ ratio: 1 })
  }
  await menu.getByTestId('delete-local-vault-button').click()
  await expect(menu.getByTestId('delete-local-vault-cancel')).toBeFocused()
  await menu.getByTestId('delete-local-vault-cancel').click()
  await expect(menu.getByTestId('delete-local-vault-button')).toBeFocused()
  await checkCleanupCancellation(menu)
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
  await expect(cancelPin).toBeVisible()
  await expect(menu).toBeHidden()
  await cancelPin.click()
  await expect(setup).toBeFocused()
  await openReturningVaultRoutes(page)
})

async function openPhoneVault(page: Page) {
  await page.setViewportSize({ width: 440, height: 956 })
  await page.getByTestId('device-protection-setup-btn').click()
  await page
    .getByTestId('setup-open-vault')
    .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
}

for (const entry of ['locked', 'unlocked'] as const) {
  test(`recovery from ${entry} vault options shows only backup providers and returns locked`, async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'simple-isolation',
      'Simple local vault',
    )
    await openPhoneVault(page)
    const name = (
      await page.getByTestId('mobile-vault-name').innerText()
    ).trim()
    const tools = page.getByTestId('header-mobile-tools-btn')
    if (entry === 'locked') {
      await page.setViewportSize({ width: 700, height: 844 })
      await page.getByTestId('mobile-lock-btn').click()
      await tools.click()
    } else {
      await page.getByTestId('mobile-keyring-switcher').click()
      await page.getByTestId('mobile-separate-keys').click()
    }
    const recover = page.getByTestId('mobile-keyring-join')
    await expect(recover).toHaveAccessibleName(
      enLocale.workspace.returning_recover,
    )
    await recover.click()
    const recovery = page.getByTestId('login-access-sheet')
    await expect(recovery.getByTestId('provider-picker-list')).toBeVisible()
    await expect(recovery.locator('#login-access-heading')).toBeFocused()
    await expect(page.getByTestId('keyrings-hub')).toBeHidden()
    await expect(page.getByTestId('keyring-card')).toBeHidden()
    await expect(page.getByTestId('vault-panel')).toBeHidden()
    await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
    await expect(page.getByRole('dialog')).toHaveCount(0)
    const back = recovery.getByTestId('login-back-to-get-started')
    await expect(back).toBeInViewport({ ratio: 1 })
    await expect(back).toHaveCSS('border-top-style', 'dotted')
    await back.click()
    await expect(recovery).toBeHidden()
    await expect(recover).toBeEnabled()
    await expect(recover).toBeFocused()
    const optionsBack = await checkMobileChoicePage(
      page.getByTestId('header-mobile-tools'),
    )
    await optionsBack.click()
    await expect(tools).toBeFocused()
    const locked = page.getByTestId('mobile-returning-vault')
    await expect(locked.getByRole('heading', { level: 1 })).toHaveText(name)
    await expect(locked.getByTestId('mobile-returning-unlock')).toBeEnabled()
    await expect(page.getByTestId('vault-panel')).toBeHidden()
  })
}

test('shows vault options as phone pages without exposing the locked or open vault underneath', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple local vault')
  await openPhoneVault(page)
  const vaultName = page.getByTestId('mobile-vault-name')
  const original = (await vaultName.innerText()).trim()
  for (const width of [440, 390, 320]) {
    await page.setViewportSize({ width, height: 700 })
    await checkOpenVaultOptions(page)
    const actions = page.getByTestId('mobile-vault-actions-btn')
    await actions.click()
    const back = await checkMobileChoicePage(
      page.getByTestId('mobile-vault-actions-sheet'),
    )
    await back.click()
    await expect(actions).toBeFocused()
  }
  await page.getByTestId('mobile-lock-btn').click()
  const lockedTitle = page
    .getByTestId('mobile-returning-vault')
    .getByRole('heading', { level: 1 })
  await expect(lockedTitle).toHaveText(original)
  for (const width of [320, 390, 440, 640, 700, 767]) {
    await page.setViewportSize({ width, height: 700 })
    await checkLockedVaultOptions(page)
  }
  const tools = page.getByTestId('header-mobile-tools-btn')
  await tools.click()
  await page.getByTestId('mobile-returning-separate').click()
  const separateKeys = page.getByTestId('mobile-keyring-create')
  await separateKeys.click()
  await expect(page.getByTestId('new-keyring-name-input')).toBeEditable()
  await page.getByTestId('new-keyring-cancel').click()
  await expect(separateKeys).toBeFocused()
  await page.getByTestId('mobile-page-back').click()
  await expect(tools).toBeFocused()
  await expect(lockedTitle).toHaveText(original)
  await page.setViewportSize({ width: 1280, height: 844 })
  await expect(page.getByTestId('mobile-returning-switch')).toBeHidden()
  await expect(page.getByTestId('keyring-card')).toHaveAttribute(
    'data-status',
    'locked',
  )
  await page.setViewportSize({ width: 390, height: 844 })
  await page.getByTestId('mobile-returning-unlock').click()
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await expect(vaultName).toHaveText(original)

  // Switching the selection must not start authentication.
  const second = 'Travel'
  await page.getByTestId('mobile-keyring-switcher').click()
  await page.getByTestId('mobile-switcher-new-vault').click()
  await page.getByTestId('login-vault-name-input').fill(second)
  await page.getByTestId('login-create-additional-vault-btn').click()
  await expect(vaultName).toHaveText(second)
  await page.getByTestId('mobile-keyring-switcher').click()
  const openChoices = page.getByTestId('mobile-open-vault')
  await expect(openChoices).toHaveCount(2)
  await expect(openChoices.filter({ hasText: second })).toHaveAttribute(
    'aria-pressed',
    'true',
  )
  await page.getByTestId('mobile-page-back').click()
  await expect(vaultName).toHaveText(second)
  await page.getByTestId('mobile-lock-btn').click()
  const choices = await checkLockedVaultPicker(page)
  await choices.filter({ hasText: original }).click()
  await expect(lockedTitle).toHaveText(original)
  await expect(page.getByTestId('mobile-returning-unlock')).toBeFocused()
  await expect(page.getByTestId('vault-panel')).toBeHidden()
  await page.getByTestId('mobile-returning-unlock').click()
  await expect(vaultName).toHaveText(original)
})

test('keeps the local-only warning above the phone tabs with and without secrets', async ({
  page,
}, testInfo) => {
  test.skip(testInfo.project.name !== 'simple-isolation', 'Simple local vault')
  await openPhoneVault(page)
  const copy = enLocale.workspace
  const banner = page.getByTestId('mobile-local-banner')
  const tabs = page.getByTestId('mobile-tab-bar')
  const title = banner.getByTestId('mobile-local-title')
  const action = banner.getByTestId('mobile-local-action')
  const warning = banner.getByTestId('mobile-local-warning')
  const dock = page.getByTestId('mobile-secrets-dock')
  const checkWarning = async (
    importId: 'vault-empty-import' | 'mobile-import-btn',
  ) => {
    await expect(banner).toHaveRole('button')
    await expect(banner.locator('button, a')).toHaveCount(0)
    await expect(title).toHaveText(copy.mobile_local_title)
    for (const part of [title, warning, action]) {
      await expect(part).toBeInViewport({ ratio: 1 })
    }
    await expect(warning).toHaveText(copy.mobile_local_warning)
    expect(
      (await bounds(warning)).top - (await bounds(title)).bottom,
    ).toBeCloseTo(4, 0)
    await expect(action).toHaveText(copy.mobile_set_up_sync)
    await expect(action).toHaveCSS('border-width', '1px')
    await expect(banner).toBeInViewport({ ratio: 1 })
    await expect(tabs).toBeInViewport({ ratio: 1 })
    const bottomInset = await tabs.evaluate(
      (element) => window.innerHeight - element.getBoundingClientRect().bottom,
    )
    expect(Math.abs(bottomInset)).toBeLessThanOrEqual(1)
    const frame = await bounds(banner)
    expect((await bounds(tabs)).top - frame.bottom).toBeCloseTo(12, 0)
    await expect(banner).toHaveCSS('border-bottom-width', '1px')
    // Empty-state actions sit in the centered list. The populated dock
    // places its actions immediately above the warning.
    for (const id of ['add-secret-btn', importId]) {
      const control = page.getByTestId(id)
      await expect(control).toBeInViewport({ ratio: 1 })
      const gap = frame.top - (await bounds(control)).bottom
      if (importId === 'mobile-import-btn') expect(gap).toBeCloseTo(12, 0)
      else expect(gap).toBeGreaterThanOrEqual(12)
    }
  }
  const checkSync = async (target: Locator) => {
    await target.click()
    await expect(page.getByTestId('mobile-tab-sync')).toHaveAttribute(
      'aria-current',
      'page',
    )
    await expect(page.getByTestId('mobile-sync')).toBeVisible()
    await expect(banner).toBeHidden()
    await page.getByTestId('mobile-tab-secrets').click()
  }
  await expect(dock).toBeHidden()
  await checkWarning('vault-empty-import')
  await checkSync(warning)
  await saveApiKeyInVault(page, 'Local test', 'synthetic-test-value')
  await expect(page.getByTestId('secret-row')).toHaveText(/Local test/)
  await expect(dock).toBeVisible()
  await page.setViewportSize({ width: 320, height: 640 })
  await checkWarning('mobile-import-btn')
  await checkSync(action)
  await page.setViewportSize({ width: 1280, height: 800 })
  await expect(tabs).toBeHidden()
  await expect(banner).toBeHidden()
  await expect(page.getByTestId('secret-row')).toBeVisible()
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
