import { DiagramLocation } from '../tests/fixtures/diagram-location'
import { checkSetupBack } from './helpers/setup-back'
import type { Locator, Page } from '@playwright/test'
import { en as enLocale } from '../tests/fixtures/locales'
import { expect, test } from './fixtures'
import { checkSetupPrimary } from './helpers/setup-primary'
import {
  checkCurrentLocation,
  checkDiagramTitle,
  checkStaticDevices,
} from './helpers/setup-diagram'
import { ExtensionConnectStepKind } from '../../nook-web-shared/src/extension/extension-connect-progress'
import {
  beginAddSyncProvider,
  openOpenVaultPanel,
  authorizeDeviceProtection,
  createLocalVaultOnLogin,
  openFirstRunProtection,
  createFirstRunKey,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  expectAppLogMilestones,
  flushNookLogPersistQueue,
  openLoginProviderSetup,
  openReturningVaultRoutes,
  readPersistedAppLogs,
  reloadUnlockWithSyncProvider,
  UI_TIMEOUT_MS,
  waitForPersistedAppLog,
  waitForVaultOperationsIdle,
  waitForVaultInitialized,
  waitForVaultSyncIdle,
  openKeyringPanel,
  openManagePage,
  ManagePage,
  expectLoginGateAfterLoad,
  E2E_UNKNOWN_ACCOUNT,
} from './helpers'

function setupBounds(locator: Locator) {
  return locator.evaluate((element) => {
    const { top, bottom, left, width, height } = element.getBoundingClientRect()
    return { top, bottom, left, width, height }
  })
}

async function expectCompactSetup(page: Page) {
  const trigger = page.getByTestId('header-mobile-tools-btn')
  await expect(trigger).toBeInViewport()
  await expect(page.getByTestId('site-footer')).toBeHidden()
  await expect(page.getByTestId('welcome-passwordless')).toBeHidden()
  await expect(page.getByTestId('keyring-more-options')).toBeHidden()
  await trigger.press('Enter')
  const tools = page.getByTestId('header-mobile-tools')
  for (const id of [
    'footer-about-link',
    'footer-privacy-link',
    'footer-terms-link',
    'footer-github-link',
  ]) {
    await expect(page.getByTestId(id)).toHaveCount(1)
    await expect(tools.getByTestId(id)).toBeVisible()
  }
  await tools.getByTestId('footer-github-link').press('Escape')
  await expect(trigger).toBeFocused()
  await expect(tools).toBeHidden()
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    ),
  ).toBeLessThanOrEqual(0)
}

test.describe('vault connect flow', () => {
  test('phone setup groups Back and the storage choice before opening local Secrets', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto('/app/')
    await openFirstRunProtection(page)
    await page.getByTestId('device-protection-setup-btn').click()
    await expect(page.getByTestId('first-run-storage-step')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expectCompactSetup(page)
    const guide = page.getByTestId('setup-guide')
    const storage = guide.getByTestId('first-run-storage-step')
    const diagram = guide.getByTestId('setup-diagram')
    await expect(diagram).toBeVisible()
    const stage = guide.getByRole('heading', {
      level: 2,
      name: enLocale.first_run.guide.local_access,
      exact: true,
    })
    await expect(stage).toHaveText(enLocale.first_run.guide.local_access)
    const back = guide.getByTestId('setup-local-back')
    const progress = guide.getByTestId('local-setup-progress')
    // Retain stage and current step for screen readers without showing duplicate titles.
    await expect(progress.locator('[aria-current="step"]')).toContainText(
      enLocale.first_run.guide.choose_storage,
    )
    await checkDiagramTitle(diagram)
    for (const context of [stage, progress]) {
      await expect(context).toHaveCSS('width', '1px')
      await expect(context).toHaveCSS('height', '1px')
    }
    const benefit = storage.getByText(
      enLocale.first_run.storage_cloud_description,
    )
    await expect(benefit).toBeVisible()
    const heading = storage.getByRole('heading', {
      name: enLocale.first_run.storage_title,
    })
    await checkSetupBack(back, heading)
    const cloud = storage.getByTestId('setup-start-cloud')
    const local = storage.getByTestId('setup-open-vault')
    await expect(cloud).toHaveAccessibleDescription(
      enLocale.first_run.storage_recommended +
        ' ' +
        enLocale.first_run.storage_cloud_description,
    )
    await expect(local).toHaveAccessibleDescription(
      enLocale.first_run.storage_local_description +
        ' ' +
        enLocale.first_run.storage_warning,
    )
    await expect(cloud).toBeInViewport({ ratio: 1 })
    await expect(local).toBeInViewport({ ratio: 1 })
    await expect(page.getByRole('dialog')).toHaveCount(0)
    await expect(storage.getByRole('table')).toHaveCount(0)
    await expect(cloud.locator('svg:visible')).toHaveCount(2)
    await expect(local.locator('svg:visible')).toHaveCount(2)
    await expect(cloud.locator('svg.lucide-chevron-right')).toBeVisible()
    await expect(local.locator('svg.lucide-chevron-right')).toHaveCount(0)
    const warning = local.getByTestId('setup-local-warning')
    await expect(warning).toHaveText(enLocale.first_run.storage_warning)
    await expect(warning.locator('svg[aria-hidden="true"]')).toBeVisible()
    await expect(warning).toBeInViewport({ ratio: 1 })
    for (const edge of ['top', 'right', 'bottom', 'left']) {
      await expect(local).toHaveCSS(`border-${edge}-style`, 'dotted')
      await expect(local).toHaveCSS(`border-${edge}-width`, '2px')
    }
    await expect(cloud).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(cloud).toHaveAccessibleName(
      enLocale.first_run.guide.sync_with_cloud,
    )
    await expect(local).toHaveAccessibleName(enLocale.first_run.guide.use_local)
    const divider = storage.getByTestId('setup-storage-or')
    await expect(divider).toHaveText(enLocale.first_run.or)
    const separator = await setupBounds(divider)
    const rules = await divider.evaluate((node) =>
      ['::before', '::after'].map((pseudo) => {
        const style = getComputedStyle(node, pseudo)
        return { width: parseFloat(style.width), height: style.height }
      }),
    )
    for (const rule of rules) {
      expect(rule.width).toBeGreaterThan(0)
      expect(rule.height).toBe('1px')
    }
    const [architecture, navigation, title, explanation, first, last, section] =
      await Promise.all([
        setupBounds(diagram),
        setupBounds(back),
        setupBounds(heading),
        setupBounds(benefit),
        setupBounds(cloud),
        setupBounds(local),
        setupBounds(storage),
      ])
    expect(architecture.width).toBeGreaterThanOrEqual(first.width - 1)
    expect(navigation.top).toBeGreaterThanOrEqual(architecture.bottom)
    expect(navigation.top - architecture.bottom).toBeLessThan(48)
    await expect(benefit).toHaveCSS('text-align', /^(left|start)$/)
    expect(title.left).toBeCloseTo(section.left, 0)
    expect(explanation.left).toBeGreaterThan(first.left)
    expect(explanation.top).toBeGreaterThanOrEqual(first.top)
    expect(explanation.bottom).toBeLessThanOrEqual(first.bottom)
    expect(first.top - title.bottom).toBeCloseTo(20, 0)
    expect(first.width).toBeCloseTo(section.width, 0)
    expect(first.height).toBeGreaterThanOrEqual(44)
    expect(last.height).toBeGreaterThanOrEqual(44)
    expect(last.top - first.bottom).toBeCloseTo(48, 0)
    expect(separator.width).toBeCloseTo(first.width * 0.6, 0)
    expect(separator.left).toBeCloseTo(first.left + first.width * 0.2, 0)
    expect(separator.top).toBeCloseTo(first.bottom, 0)
    expect(separator.bottom).toBeCloseTo(last.top, 0)
    expect(first.width).toBeCloseTo(last.width, 0)
    await expect(guide.getByTestId('welcome-how-it-works')).toHaveCount(0)
    await checkStaticDevices(diagram, enLocale.first_run.guide)
    await expect(diagram.getByRole('switch')).toHaveCount(0)
    await checkCurrentLocation(diagram, DiagramLocation.Cloud)
    await back.click()
    const resume = page.getByTestId('first-run-create-keyring-btn')
    await expect(resume).toBeFocused()
    await expect(resume).toHaveAccessibleName(
      enLocale.first_run.create_my_vault,
    )
    await expect(resume).toHaveAccessibleDescription('')
    await checkSetupPrimary(resume)
    await expect(resume.locator('svg.lucide-plus')).toBeVisible()
    await expect(page.getByTestId('device-protection-setup-btn')).toHaveCount(0)
    await expect(
      page.getByTestId('device-protection-device-passphrase-choice'),
    ).toHaveCount(0)
    await expect(page.getByTestId('setup-local-review-title')).toHaveCount(0)
    await openReturningVaultRoutes(page)
    await expect(page.getByTestId('login-join-keyring-btn')).toBeVisible()
    await expect(page.getByTestId('login-connect-storage-btn')).toBeVisible()
    await page.getByTestId('welcome-existing-routes-back').press('Enter')
    await expect(page.getByTestId('welcome-returning')).toBeFocused()
    await resume.press('Enter')
    await expect(heading).toBeFocused()
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
    // Keeping it on this device creates the vault at once; nothing asks for
    // a name.
    await local.click()
    await expect(page.getByTestId('mobile-tab-secrets')).toHaveAttribute(
      'aria-current',
      'page',
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await expect(page.getByTestId('mobile-local-banner')).toBeVisible()
    await expect(page.getByTestId('vault-panel-open')).toHaveCount(0)
    await expect(page.getByTestId('keyring-protection')).toHaveCount(0)
    await expect(page.getByTestId('login-vault-name-input')).toHaveCount(0)
  })

  test('resizing setup keeps focus on the explicit sync choice without a preview toggle', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createFirstRunKey(page)
    const guide = page.getByTestId('setup-guide')
    const diagram = guide.getByTestId('setup-diagram')
    const labels = enLocale.first_run.guide
    const cloud = guide.getByTestId('setup-start-cloud')
    await cloud.focus()
    const badge = cloud.getByTestId('setup-cloud-recommended')
    await expect(badge).toHaveText(enLocale.first_run.storage_recommended)
    for (const width of [320, 390, 440, 640, 700, 767, 1280]) {
      await page.setViewportSize({ width, height: 844 })
      await checkDiagramTitle(diagram)
      await expect(cloud).toBeFocused()
      const [button, icon, recommendation, chevron] = await Promise.all([
        setupBounds(cloud),
        setupBounds(cloud.locator('svg.lucide-cloud')),
        setupBounds(badge),
        setupBounds(cloud.locator('svg.lucide-chevron-right')),
      ])
      expect(icon.left).toBeGreaterThan(button.left)
      expect(icon.width).toBeCloseTo(23, 0)
      expect(icon.left + icon.width).toBeLessThan(recommendation.left)
      expect(recommendation.left + recommendation.width).toBeLessThan(
        chevron.left,
      )
      expect(chevron.width).toBeCloseTo(18, 0)
      expect(chevron.left + chevron.width).toBeLessThan(
        button.left + button.width,
      )
      await expect(diagram.getByRole('switch')).toHaveCount(0)
      await expect(diagram.getByRole('button')).toHaveCount(0)
      await expect(guide.getByTestId('first-run-storage-step')).toBeVisible()
    }
    const progress = guide.getByTestId('local-setup-progress')
    await expect(progress).toContainText(labels.choose_storage)
    await expect(progress).toHaveCSS('width', '1px')
    const stage = guide.getByRole('heading', {
      level: 2,
      name: enLocale.first_run.guide.local_access,
      exact: true,
    })
    await expect(stage).toBeAttached()
    await expect(stage).toHaveCSS('width', '1px')
    await checkSetupBack(
      guide.getByTestId('setup-local-back'),
      guide.getByRole('heading', { name: enLocale.first_run.storage_title }),
    )
    await expect(cloud).toBeFocused()
  })

  test('compact join and backup setup keep navigation and return focus to the selected route', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 640 })
    await page.goto('/app/')
    await openReturningVaultRoutes(page)
    const invite = page.getByTestId('login-join-keyring-btn')
    await invite.press('Enter')
    const link = page.getByTestId('enrollment-code-input')
    await expect(link).toBeVisible()
    const joinBack = page.getByTestId('join-back')
    const joinTitle = page.locator('#join-route-heading')
    await expect(joinTitle).toBeFocused()
    await checkSetupBack(joinBack, joinTitle)
    const google = page.getByTestId('drive-invite-sign-in')
    const manual = page.getByTestId('submit-enrollment-code-btn')
    await expect(google).toHaveAccessibleName(
      enLocale.provider_setup.sign_in_with_google,
    )
    await checkSetupPrimary(google)
    await expect(manual).toHaveAccessibleName(enLocale.receiver.open_link)
    await expect(manual).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await expect(manual).toHaveCSS('border-top-width', '1px')
    await expect(manual).toHaveCSS('font-weight', '500')
    await page.keyboard.press('Shift+Tab')
    await expect(joinBack).toBeFocused()
    // Drive invitation preparation temporarily removes this action from the tab order.
    await expect(google).toBeEnabled()
    await page.keyboard.press('Tab')
    await expect(google).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(link).toBeFocused()
    await expectCompactSetup(page)
    const guide = page.getByTestId('receiver-setup-guide')
    const diagram = guide.getByTestId('setup-diagram')
    const figure = guide.getByRole('figure')
    const current = guide
      .getByTestId('receiver-steps')
      .locator('[aria-current="step"]')
    await expect(guide.getByTestId('receiver-steps')).toHaveCSS('width', '1px')
    await expect(current).toBeAttached()
    const step = await current.innerText()
    await checkStaticDevices(diagram, enLocale.first_run.guide)
    await checkDiagramTitle(diagram)
    await checkCurrentLocation(diagram, DiagramLocation.Others)
    await expect(diagram.getByRole('switch')).toHaveCount(0)
    await page.setViewportSize({ width: 1280, height: 800 })
    await checkDiagramTitle(diagram)
    await expect(figure.getByTestId('welcome-how-it-works')).toHaveCount(0)
    await page.setViewportSize({ width: 320, height: 640 })
    await expect(current).toHaveText(step, { useInnerText: true })
    await checkDiagramTitle(diagram)
    await checkCurrentLocation(diagram, DiagramLocation.Others)
    await joinBack.press('Enter')
    await expect(invite).toBeFocused()
    const backup = page.getByTestId('login-connect-storage-btn')
    await backup.press('Enter')
    const recovery = page.locator('#login-access-heading')
    await expect(recovery).toBeFocused()
    const recoveryBack = page.getByTestId('login-back-to-get-started')
    await checkSetupBack(recoveryBack, recovery)
    await page.keyboard.press('Shift+Tab')
    await expect(recoveryBack).toBeFocused()
    await expect(page.getByTestId('login-provider-setup')).toBeVisible()
    await expectCompactSetup(page)
    await checkDiagramTitle(page.getByTestId('setup-diagram'))
    await checkCurrentLocation(
      page.getByTestId('setup-diagram'),
      DiagramLocation.Cloud,
    )
    await recoveryBack.press('Enter')
    await expect(backup).toBeFocused()
    await checkCurrentLocation(
      page.getByTestId('welcome-diagram'),
      DiagramLocation.Others,
    )
    await backup.click()
    await page.getByTestId('provider-option-github').click()
    await expect(page.getByTestId('github-setup-connection-step')).toBeVisible()
    await checkDiagramTitle(page.getByTestId('setup-diagram'))
    await checkCurrentLocation(
      page.getByTestId('setup-diagram'),
      DiagramLocation.Cloud,
    )
    await expect(page.getByTestId('github-setup-sync-step')).toBeVisible()
    await expect(page.getByTestId('connect-provider-btn')).toBeHidden()
  })

  test('creates local vault with device keys and opens vault', async ({
    page,
  }) => {
    await page.goto('/app/')

    await waitForVaultInitialized(page)
    await expect(page.getByTestId('login-create-vault-chooser')).toBeVisible()
    await createLocalVaultOnLogin(page)

    await expectAppLogMilestones(page, [
      {
        scope: 'wasm-connect',
        level: 'info',
        messageIncludes: 'connect complete',
      },
      {
        scope: 'vault-session',
        level: 'info',
        messageIncludes: 'vault session unlocked',
      },
      {
        scope: 'vault-local',
        level: 'info',
        messageIncludes: 'local vault created',
      },
    ])

    await expect(page.getByTestId('vault-panel')).toBeVisible()
    // A reload replaces the WASM manager while retaining the encrypted local
    // projection. Unlocking must restore vault crypto from that cache before
    // the default secret-page query runs.
    await page.reload()
    await authorizeDeviceProtection(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible()
    await flushNookLogPersistQueue(page)
    const logs = await readPersistedAppLogs(page)
    expect(
      logs.some(
        (entry) =>
          entry.scope === 'vault-sync' &&
          entry.data?.includes('Vault crypto not initialized'),
      ),
    ).toBeFalsy()
    await expect(page.getByTestId('login-gate')).not.toBeVisible()
    // From the ordinary workspace, the vault offers the extension and the
    // keyring's Add provider action offers Google Drive.
    await openOpenVaultPanel(page)
    await expect(page.getByTestId('vault-extension-install')).toBeVisible()
    await beginAddSyncProvider(page)
    await page.getByTestId('provider-option-oauth-file').click()
    await expect(page.getByTestId('google-oauth-setup')).toBeVisible()
  })

  test('github setup keeps sync step locked until token is entered', async ({
    page,
  }) => {
    await page.goto('/app/')

    await openLoginProviderSetup(page)
    await page.getByTestId('provider-option-github').click()
    await expect(page.getByTestId('github-setup-connection-step')).toBeVisible()
    await expect(page.getByTestId('github-setup-sync-step')).toBeVisible()
    await expect(page.getByTestId('connect-provider-btn')).not.toBeVisible()
  })

  test('keeps creation and import as separate first-vault workflows', async ({
    page,
  }) => {
    await page.goto('/app/')

    await waitForVaultInitialized(page)
    await expect(page.getByTestId('login-create-vault-chooser')).toBeVisible()
    await expect(page.getByTestId('first-vault-start')).toBeVisible()
    await expect(page.getByTestId('get-started-path-sentinel')).toHaveCount(0)
    await expect(page.getByTestId('get-started-path-join')).toHaveCount(0)
    await expect(page.getByTestId('replication-mode-select')).toHaveCount(0)

    await expect(page.getByTestId('device-protection-setup-btn')).toBeEnabled()
    await expect(page.getByTestId('login-paths')).toHaveCount(0)
    const welcomeDiagram = page.getByTestId('welcome-diagram')
    await checkDiagramTitle(welcomeDiagram)
    await checkCurrentLocation(welcomeDiagram, DiagramLocation.Device)
    const previous = page.getByTestId('welcome-returning')
    await expect(previous).toBeVisible()
    await previous.focus()
    await previous.press('Enter')
    const returning = page.getByTestId('returning-vault-routes')
    await expect(
      page.getByRole('heading', {
        level: 2,
        name: enLocale.first_run.open_your_vault,
      }),
    ).toBeFocused()
    await expect(page.getByTestId('welcome-returning-back')).toHaveCount(0)
    await expect(
      returning.getByRole('button', {
        name: enLocale.first_run.path_add_device,
      }),
    ).toHaveAccessibleDescription(enLocale.first_run.invitation_hint)
    await expect(
      returning.getByRole('button', { name: enLocale.first_run.path_recover }),
    ).toHaveAccessibleDescription(enLocale.first_run.backup_hint)
    await expect(page.getByTestId('device-protection-setup-btn')).toHaveCount(0)
    await expect(page.getByTestId('receiver-steps')).toHaveCount(0)
    await expect(page.getByTestId('receiver-save-offline')).toHaveCount(0)
    await expect(page.getByTestId('login-access-check-link')).toHaveCount(0)
    await page.getByTestId('login-connect-storage-btn').click()
    await expect(page.getByTestId('login-provider-setup')).toBeVisible()
    await expect(page.getByTestId('first-vault-start')).not.toBeVisible()
    await expect(page.getByTestId('vault-panel')).not.toBeVisible()
    await expect(page.getByTestId('github-source-link')).toHaveAttribute(
      'href',
      'https://github.com/meta-secret/nook',
    )
    await checkSetupBack(
      page.getByTestId('login-back-to-get-started'),
      page.locator('#login-access-heading'),
    )
    await page.getByTestId('login-back-to-get-started').click()
    await expect(page.getByTestId('login-connect-storage-btn')).toBeFocused()
    await expect(page.getByTestId('welcome-existing-routes')).toBeVisible()
    await page.getByTestId('welcome-existing-routes-back').press('Enter')
    await expect(returning).toBeHidden()
    await checkDiagramTitle(welcomeDiagram)
    await checkCurrentLocation(welcomeDiagram, DiagramLocation.Device)
    await expect(previous).toBeFocused()
    await expect(page.getByTestId('device-protection-setup-btn')).toBeVisible()
  })

  test('the connect route owns create and join and reports its steps to the extension', async ({
    page,
  }) => {
    // The extension opens its connect route with no start choice; the page
    // opens one runtime port to the extension id in the URL, named with the
    // side panel's connect id, and reports where it is. This browser has no
    // vault, so it offers create or join.
    await page.addInitScript(() => {
      const steps: unknown[] = []
      const connected: string[] = []
      const port = {
        postMessage: (step: unknown) => steps.push(step),
        disconnect: () => connected.push('disconnected'),
        onDisconnect: { addListener: () => {} },
      }
      Object.assign(window, {
        __nookConnectSteps: steps,
        __nookConnectedTo: connected,
        chrome: {
          runtime: {
            connect: (extensionId: string, info: { readonly name: string }) => {
              connected.push(`${extensionId}/${info.name}`)
              return port
            },
          },
        },
      })
    })
    const connect = new URLSearchParams({
      device_id: 'side-panel-device',
      device_public_key: 'age1sidepanel',
      device_signing_public_key: 'side-panel-signing-key',
      extension_id: 'side-panel-extension',
      device_label: 'Nook Extension',
      connect_id: 'side-panel-connect',
      scopes: 'vault-access,password-filling',
    })
    await page.setViewportSize({ width: 390, height: 844 })
    await page.goto(`/extension-connect?${connect}`)
    await waitForVaultInitialized(page)
    await expect(page.getByTestId('first-vault-start')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(page.getByTestId('legal-header-back')).toBeInViewport()
    await page.getByTestId('header-mobile-tools-btn').click()
    const tools = page.getByTestId('header-mobile-tools')
    await expect(tools.getByTestId('github-source-link')).toBeVisible()
    await expect(tools.getByTestId(/^footer-/)).toHaveCount(0)
    await page.keyboard.press('Escape')
    await expect(tools).toBeHidden()
    await expect(page.getByTestId('device-protection-setup-btn')).toBeVisible()
    await openReturningVaultRoutes(page)
    await expect(page.getByTestId('login-join-keyring-btn')).toBeVisible()
    await expect
      .poll(() =>
        page.evaluate((): unknown => Reflect.get(window, '__nookConnectSteps')),
      )
      .toEqual([
        { kind: ExtensionConnectStepKind.Opened },
        { kind: ExtensionConnectStepKind.Choosing },
      ])
    expect(
      await page.evaluate((): unknown =>
        Reflect.get(window, '__nookConnectedTo'),
      ),
    ).toEqual(['side-panel-extension/side-panel-connect'])
  })

  test('shows login gate on first visit', async ({ page }) => {
    await page.goto('/app/')

    await expect(page.getByTestId('login-gate')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('login-create-vault-chooser')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('vault-panel')).not.toBeVisible()
  })

  test('searches Help locally and opens one topic at a time from the login gate', async ({
    page,
  }) => {
    await page.goto('/app/')

    await expectLoginGateAfterLoad(page)
    await expect(page.getByTestId('help-open-btn')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('help-open-btn').click({
      noWaitAfter: true,
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('help-page')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/help$/)
    const help = page.getByTestId('help-page')
    const navigation = help.getByTestId('help-navigation')
    const search = help.getByTestId('help-search')
    const articles = help.getByTestId(/^help-section-/)
    await expect(help.getByRole('heading', { level: 1 })).toBeFocused()
    await expect(
      page.getByRole('button', { name: 'Back', exact: true }),
    ).toHaveCount(1)
    await expect(page.getByTestId('help-header-close')).toHaveCount(0)
    await expect(navigation).toBeVisible()
    await expect(help.getByTestId('help-section-how-it-works')).toBeVisible()
    const visual = help.getByTestId('help-visual')
    await expect(visual).toHaveAccessibleName(
      enLocale.help.articles.how_it_works.title,
    )
    await expect(visual.getByTestId('help-device-diagram')).toBeVisible()
    await expect(visual.locator('.location[aria-current="step"]')).toHaveCount(
      0,
    )
    await expect(articles).toHaveCount(1)
    await navigation.getByTestId('help-navigation-sync').press('Enter')
    await expect(help.getByTestId('help-section-sync')).toBeVisible()
    await expect(visual).toHaveAccessibleName(enLocale.help.articles.sync.title)
    await expect(visual).toContainText(enLocale.first_run.guide.my_device)
    await expect(visual.getByTestId('help-device-diagram')).toHaveCount(0)
    await expect(articles).toHaveCount(1)

    await search.fill('no-matching-help-topic')
    await expect(help.getByTestId('help-no-results')).toBeVisible()
    await expect(articles).toHaveCount(0)
    await expect(visual).toHaveCount(0)
    await search.press('Escape')
    await expect(search).toHaveValue('')
    await expect(search).toBeFocused()
    await expect(help.getByTestId('help-no-results')).toHaveCount(0)
    await search.fill('kDbX')
    await expect(navigation.getByTestId('help-navigation-export')).toBeVisible()
    await expect(navigation.getByTestId('help-navigation-join')).toHaveCount(0)
    const article = help.getByTestId('help-section-export')
    await expect(article).toContainText('KDBX')
    await search.press('Enter')
    await expect(article.getByRole('heading', { level: 2 })).toBeFocused()
    await expect(page).toHaveURL(/\/help$/)
    await help.getByTestId('help-search-clear').click()
    await expect(search).toHaveValue('')
    await expect(search).toBeFocused()
    await article.getByTestId('help-related-import').press('Enter')
    await expect(
      help
        .getByTestId('help-section-import')
        .getByRole('heading', { level: 2 }),
    ).toBeFocused()
    await navigation.getByTestId('help-navigation-join').click()
    await expect(help.getByTestId('help-section-join')).toBeVisible()
    await page.getByTestId('help-close-btn').click({
      noWaitAfter: true,
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('login-gate')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('help-open-btn')).toBeFocused()
  })

  test('finds visual labels and export formats in Help on a phone', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 740 })
    await page.goto('/help')
    const help = page.getByTestId('help-page')
    const search = help.getByTestId('help-search')
    await expect(search).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    const visual = help.getByTestId('help-visual')
    await search.fill(enLocale.help.visual.other_domain)
    await expect(visual).toHaveAccessibleName(
      enLocale.help.articles.extension.title,
    )
    await expect(visual).toContainText(enLocale.help.visual.other_domain)
    await search.fill('data.pgp')
    await expect(visual).toHaveAccessibleName(
      enLocale.help.articles.export.title,
    )
    await expect(visual).toContainText('data.pgp')
    await expect(page).toHaveURL(/\/help$/)
    await search.press('Escape')
    const topics = help.getByTestId('help-topic-toggle')
    await topics.click()
    await help.getByTestId('help-navigation-invite').click()
    await expect(topics).toHaveAttribute('aria-expanded', 'false')
    await expect(visual).toHaveAccessibleName(
      enLocale.help.articles.invite.title,
    )
    await expect(visual).toContainText(enLocale.help.visual.separate_channels)
    expect(
      await help.evaluate(
        (element) => element.scrollWidth <= element.clientWidth,
      ),
    ).toBe(true)
  })

  test('loads Help directly and returns to the locked vault without unlocking', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await page.getByTestId('header-lock-vault-btn').click()
    await expectLoginGateAfterLoad(page)
    await page.goto('/help')
    await expect(page.getByTestId('help-search')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/help$/)
    await page.getByTestId('help-close-btn').click()
    await expectLoginGateAfterLoad(page)
    await expect(page.getByTestId('vault-panel')).toHaveCount(0)
    await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
  })

  test('add provider from storage settings while connected', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    // Without a provider, Sync opens from the keyring panel's "Add a sync
    // provider", so the picker is already open.
    await openManagePage(page, ManagePage.Sync)
    await beginAddSyncProvider(page)
    await expect(page.getByTestId('provider-picker-list')).toBeVisible()
    await expect(page.getByTestId('provider-option-local')).toHaveCount(0)
    await page.getByTestId('provider-option-github').click()
    await expect(page.getByTestId('github-token-setup')).toBeVisible()
    // Adding a provider is its own page: Back leaves it unsaved.
    await page.getByTestId('keyring-page-back').click()
    await expect(page.getByTestId('provider-picker-list')).toHaveCount(0)
    await openKeyringPanel(page)
    await expect(page.getByTestId('keyring-panel-provider-github')).toHaveCount(
      0,
    )
  })

  test('unlocks the vault after passkey authorization on reload', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    await page.evaluate(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await page.reload()
    await authorizeDeviceProtection(page)
    await expect
      .poll(
        () => page.evaluate(() => Boolean(window.__nookVault?.isAuthenticated)),
        { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
      )
      .toBe(true)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(page.getByTestId('login-gate')).not.toBeVisible()
  })

  test('stays locked after reload when user locked the vault', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    await page.getByTestId('header-lock-vault-btn').click()
    await expect(page.getByTestId('login-gate')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(page.getByTestId('passkey-auth-overlay')).toBeHidden()

    await waitForPersistedAppLog(page, {
      scope: 'vault-session',
      level: 'info',
      messageIncludes: 'vault locked',
    })

    await page.reload()
    await expectLoginGateAfterLoad(page)
    await expect(page.getByTestId('vault-panel')).not.toBeVisible()
  })

  test('removes a saved sync provider from vault settings', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createLocalVaultOnLogin(page)
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })

    await reloadUnlockWithSyncProvider(page, {
      providers: [
        {
          id: 'e2e-sync-drive',
          label: 'Google Drive (e2e)',
          fileName: 'nook-e2e-remove.yaml',
          accessToken: 'ya29.e2e_stub_access_token',
          account: E2E_UNKNOWN_ACCOUNT,
        },
      ],
    })

    await openManagePage(page, ManagePage.Sync)
    const driveProvider = page.getByTestId('settings-provider-oauth-file')
    await expect(driveProvider).toBeVisible()

    const removeBtn = page.getByTestId('remove-provider-e2e-sync-drive')
    await expect(removeBtn).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    // An in-flight periodic sync reads the provider snapshot; removing a row
    // while it runs lets that read restore the previous provider set.
    await waitForVaultSyncIdle(page)
    await waitForVaultOperationsIdle(page)

    page.once('dialog', (dialog) => dialog.accept())
    await removeBtn.click()

    await expect(page.getByTestId('login-gate')).not.toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(page.getByTestId('keyring-page')).toBeVisible()
    await expect(page.getByTestId('settings-provider-oauth-file')).toHaveCount(
      0,
    )
    await expect(page.getByTestId('sync-providers-empty')).toBeVisible()
  })
})
