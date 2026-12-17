import { checkSetupDiagram } from './helpers/setup-diagram'
import { en as enLocale } from '../tests/fixtures/locales'
import { assertGroupsDoNotOverlap } from './helpers/provider-layout'
import { ru as ruLocale } from '../tests/fixtures/locales'
import { ReplicationType } from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { expect, test, type Page } from './fixtures'
import { createLocalE2eGoogleDriveVaultStub } from './drive-stub'
import { E2E_GOOGLE_ACCOUNT_EMAIL } from './google-identity-stub'
import {
  addSecret,
  beginAddSyncProvider,
  expectKeyringMembers,
  expectWelcomeButtonFits,
  attachNookLogsForTest,
  assertVaultReady,
  openVaultAfterKeyringJoin,
  redeemKeyringEnrollmentCode,
  clearBrowserVault,
  createIsolatedContext,
  createLocalVaultOnLogin,
  e2eDriveFolderId,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  SENTINEL_APP,
  enrollmentCodeFromLink,
  localizeAppLinkForE2e,
  expandSettingsSection,
  assertAppLogsDoNotLeak,
  openLoginProviderSetup,
  openReturningVaultRoutes,
  openOnboardDevicePanel,
  showIssuedEnrollmentLink,
  pickOnboardInviteAccount,
  openStorageSettings,
  revealSecretValue,
  seedGithubSyncProvidersWhileUnlocked,
  seedUnscopedOauthFileProvidersForEnrollment,
  seedOauthFileSyncProvidersWhileUnlocked,
  signedSentinelInvitation,
  UI_TIMEOUT_MS,
  uniqueSecretKey,
  parseJson,
  requireRecord,
  unlockInviteForCloud,
  waitForVaultAppMount,
  answerPasskeyPrompt,
  passExtensionStep,
  E2E_GOOGLE_ACCOUNT,
  e2eAccount,
  openManagePage,
  ManagePage,
} from './helpers'

const SIMPLE_SECRET_VALUE = 'architecture-simple-secret-value'
const ONBOARD_PASSWORD = 'architecture-onboard-password-1'
const SHARED_JOINER_IDENTITY = 'joiner@example.com'
const SHARED_SECRET_VALUE = 'architecture-shared-secret-value'
const SHARED_JOINER_TOKEN = 'ya29.architecture-shared-joiner-token'

const PERSONAL_ONLY_PROVIDER = {
  id: 'architecture-personal-only-github',
  label: 'Personal-only GitHub',
  repository: 'personal-only-vault',
  token: 'ghp_architecture_personal_only',
}
const SHARED_PROVIDER = {
  id: 'architecture-shared-provider',
  label: 'Shared architecture drive',
  fileName: 'architecture-shared.yaml',
  accessToken: 'ya29.architecture-shared-provider-token',
  account: E2E_GOOGLE_ACCOUNT,
}

async function lastMockPrfOutput(page: Page) {
  return page.evaluate(() =>
    ((v) => (v ? v : ''))(
      (
        window as Window & {
          __nookE2eLastPrfOutput?: string
        }
      ).__nookE2eLastPrfOutput,
    ),
  )
}

async function continueToPathChooser(page: Page) {
  // Simple and unified apps offer the two vault paths. Sentinel opens its creation chooser.
  await expect(
    page
      .getByTestId('first-vault-start')
      .or(page.getByTestId('get-started-path-chooser'))
      .first(),
  ).toBeVisible()
}

async function setLegacyReplicationForProviderTest(
  page: Page,
  mode: ReplicationType,
) {
  await page.evaluate((replicationMode) => {
    const testWindow = window as Window & {
      __nookVault?: { draftReplicationType: ReplicationType }
    }
    if (testWindow.__nookVault) {
      testWindow.__nookVault.draftReplicationType = replicationMode
    }
  }, mode)
}

async function checkSharedReplicationProviders(page: Page) {
  await setLegacyReplicationForProviderTest(page, ReplicationType.Shared)
  await openLoginProviderSetup(page)

  await expect(page.getByTestId('provider-picker-list')).toBeVisible()
  const github = page.getByTestId('provider-option-github')
  await expect(github).toBeDisabled()
  await expect(page.getByTestId('provider-option-s3')).toBeDisabled()
  await expect(github).toContainText('selected replication mode')
  await expect(page.getByTestId('provider-option-oauth-file')).toBeEnabled()
  await expect(page.getByTestId('provider-option-icloud')).toHaveCount(0)
  await expect(
    page.getByText(enLocale.existing_backup.icloud_invite_hint),
  ).toBeVisible()
  await assertGroupsDoNotOverlap(page, [
    'provider-option-github',
    'provider-option-oauth-file',
    'provider-option-s3',
  ])
}

test.describe('vault architecture modes', () => {
  test.beforeEach(async ({ page }, testInfo) => {
    // Sentinel has its own origin. The unified site hosts its vault under /app/.
    await page.goto(testInfo.project.name === 'sentinel-app' ? '/' : '/app/')
    await clearBrowserVault(page)
    await page.reload()
    await expect(page.getByTestId('login-create-vault-chooser')).toBeVisible({
      timeout: UI_TIMEOUT_MS * 2,
    })
  })

  test('follows the system theme until the user chooses one', async ({
    page,
  }) => {
    await page.evaluate(() => localStorage.removeItem('nook_color_mode'))
    await page.emulateMedia({ colorScheme: 'light' })
    await page.reload()

    const app = page.locator('main')
    await expect(app).not.toHaveClass(/dark/)
    await expect(page.getByTestId('theme-toggle-btn')).toHaveAttribute(
      'aria-label',
      /dark/i,
    )

    await page.emulateMedia({ colorScheme: 'dark' })
    await expect(app).toHaveClass(/dark/)
    await expect(page.getByTestId('theme-toggle-btn')).toHaveAttribute(
      'aria-label',
      /light/i,
    )

    await page.getByTestId('theme-toggle-btn').click()
    await expect(app).not.toHaveClass(/dark/)
    await page.emulateMedia({ colorScheme: 'light' })
    await page.emulateMedia({ colorScheme: 'dark' })
    await expect(app).not.toHaveClass(/dark/)
    await page.reload()
    await expect(app).not.toHaveClass(/dark/)
  })

  test(
    'routes a sentinel vault into its participant ceremony',
    SENTINEL_APP,
    async ({ page }) => {
      await expect(page.getByTestId('mode-group-device')).toHaveCount(0)
      await expect(page.getByTestId('keyrings-hero')).toBeVisible()
      await expect(page.getByTestId('get-started-path-chooser')).toBeVisible()

      await continueToPathChooser(page)
      await expect(page.getByTestId('get-started-path-chooser')).toBeVisible()
      await expect(page.getByTestId('get-started-path-simple')).toHaveCount(0)
      await expect(page.getByTestId('get-started-path-sentinel')).toBeVisible()
      await expect(page.getByTestId('get-started-path-join')).toHaveCount(0)
      await expect(page.getByTestId('mode-group-vault')).toHaveCount(0)
      await expect(page.getByTestId('mode-group-replication')).toHaveCount(0)
      await expect(page.getByTestId('create-vault-wizard-create')).toHaveCount(
        0,
      )
      await expect(page.getByTestId('mode-group-onboarding')).toHaveCount(0)
      await expect(
        page.getByTestId('mode-group-provider-capability'),
      ).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-genesis-introduction'),
      ).toHaveCount(0)
      await expect(page.getByTestId('replication-mode-select')).toHaveCount(0)
      await expect(
        page.getByTestId('create-vault-wizard-nav-replication'),
      ).toHaveCount(0)

      await page.getByTestId('get-started-path-sentinel').click()
      await expect(page.getByTestId('sentinel-dashboard-choice')).toBeVisible()
      await expect(
        page.getByTestId('sentinel-genesis-policy-step'),
      ).toHaveCount(0)
      await page.getByTestId('sentinel-dashboard-card-stack').click()
      await expect(
        page.getByTestId('sentinel-onboarding-roster-next'),
      ).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-genesis-policy-step'),
      ).toHaveCount(0)
      await expect(page.getByTestId('login-connect-storage-btn')).toHaveCount(0)
      await expect(
        page.getByTestId('login-create-vault-chooser'),
      ).toHaveAttribute('data-sentinel-dashboard', 'card-stack')
      await expect(page.getByTestId('passkey-auth-overlay')).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-onboarding-create-keys'),
      ).toBeVisible()
      const initialSummary = page.getByTestId(
        'sentinel-onboarding-vault-summary',
      )
      const initialSummaryDetails = page.getByTestId(
        'sentinel-onboarding-summary-details',
      )
      await expect(initialSummary).toHaveAttribute('data-layout', 'compact')
      await expect(
        page.getByTestId('sentinel-onboarding-guidance'),
      ).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-onboarding-summary-name'),
      ).toHaveText('NOT SET')
      await expect(
        page.getByTestId('sentinel-onboarding-summary-policy'),
      ).toHaveText('NOT SET')
      const initialSummaryDetailsBox = await initialSummaryDetails.boundingBox()
      if (!initialSummaryDetailsBox) {
        throw new Error('Initial Sentinel summary must have a layout box')
      }
      expect(initialSummaryDetailsBox.height).toBeLessThan(90)
      const brandBox = await page
        .getByTestId('sentinel-dashboard-brand')
        .boundingBox()
      const backButtonBox = await page
        .getByTestId('sentinel-dashboard-back')
        .boundingBox()
      const progressBox = await page
        .getByTestId('sentinel-onboarding-progress')
        .boundingBox()
      if (!brandBox || !backButtonBox || !progressBox) {
        throw new Error('Sentinel masthead and progress must have layout boxes')
      }
      expect(brandBox.y).toBeLessThan(progressBox.y)
      expect(brandBox.y).toBeLessThan(96)
      expect(brandBox.height).toBeLessThan(64)
      expect(
        progressBox.y - (brandBox.y + brandBox.height),
      ).toBeLessThanOrEqual(24)
      expect(backButtonBox.x).toBeGreaterThan(brandBox.x + brandBox.width)
      expect(
        Math.abs(
          backButtonBox.y +
            backButtonBox.height / 2 -
            (brandBox.y + brandBox.height / 2),
        ),
      ).toBeLessThan(8)
      await expect(page.getByTestId('sentinel-genesis-name-input')).toHaveCount(
        0,
      )
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toHaveCount(0)
      await page.getByTestId('sentinel-onboarding-create-keys').click()
      // Creating the keys makes this browser's key with its passkey.
      const keysReady = page.getByTestId('sentinel-genesis-name-step')
      const prompt = page.getByTestId('device-protection-gate')
      await expect(keysReady.or(prompt).first()).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      if (await prompt.isVisible()) await answerPasskeyPrompt(page)
      await expect(page.getByTestId('sentinel-genesis-name-step')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await expect(
        page.getByTestId('sentinel-genesis-policy-step'),
      ).toHaveCount(0)
      const actionsColumn = page.getByTestId(
        'sentinel-onboarding-actions-column',
      )
      const summaryColumn = page.getByTestId(
        'sentinel-onboarding-summary-column',
      )
      const nameStep = actionsColumn.getByTestId('sentinel-genesis-name-step')
      const vaultSummary = summaryColumn.getByTestId(
        'sentinel-onboarding-vault-summary',
      )
      await expect(nameStep).toBeVisible()
      await expect(nameStep).toContainText('Name vault')
      await expect(nameStep).not.toContainText('login.')
      await expect(
        page.getByTestId('sentinel-onboarding-continue-policy'),
      ).toHaveText('Continue')
      await expect(vaultSummary).toBeVisible()
      await expect(
        summaryColumn.getByTestId('sentinel-onboarding-summary-name'),
      ).toContainText('NOT SET')
      await expect(
        summaryColumn.locator('input, [role="combobox"]'),
      ).toHaveCount(0)
      const nameStepBox = await nameStep.boundingBox()
      const vaultSummaryBox = await vaultSummary.boundingBox()
      const actionsColumnBox = await actionsColumn.boundingBox()
      const summaryColumnBox = await summaryColumn.boundingBox()
      if (
        !nameStepBox ||
        !vaultSummaryBox ||
        !actionsColumnBox ||
        !summaryColumnBox
      ) {
        throw new Error('Sentinel setup columns must have layout boxes')
      }
      expect(nameStepBox.x).toBeLessThan(vaultSummaryBox.x)
      expect(summaryColumnBox.width).toBeGreaterThan(actionsColumnBox.width)
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toHaveCount(0)
      await expect(
        summaryColumn.getByTestId('sentinel-onboarding-summary-policy'),
      ).toContainText('NOT SET')
      await page
        .getByTestId('sentinel-genesis-name-input')
        .fill('Ordered Sentinel')
      await expect(
        summaryColumn.getByTestId('sentinel-onboarding-summary-name'),
      ).toHaveText('Ordered Sentinel')
      await page.getByTestId('sentinel-onboarding-continue-policy').click()
      await expect(page.getByTestId('sentinel-genesis-name-step')).toHaveCount(
        0,
      )
      const createKeysCard = actionsColumn.getByTestId(
        'sentinel-onboarding-create-keys',
      )
      const nameSummaryCard = actionsColumn.getByTestId(
        'sentinel-onboarding-name-summary-card',
      )
      await expect(nameSummaryCard).toBeVisible()
      await expect(nameSummaryCard).toContainText('Ordered Sentinel')
      await expect(nameSummaryCard).toBeEnabled()
      const policyStep = actionsColumn.getByTestId(
        'sentinel-genesis-policy-step',
      )
      await expect(policyStep).toBeVisible()
      const createKeysCardBox = await createKeysCard.boundingBox()
      const nameSummaryCardBox = await nameSummaryCard.boundingBox()
      const policyStepBox = await policyStep.boundingBox()
      if (!createKeysCardBox || !nameSummaryCardBox || !policyStepBox) {
        throw new Error('Sentinel action sequence must have layout boxes')
      }
      expect(policyStepBox.x).toBeLessThan(vaultSummaryBox.x)
      expect(nameSummaryCardBox.y).toBeGreaterThan(createKeysCardBox.y)
      expect(policyStepBox.y).toBeGreaterThan(nameSummaryCardBox.y)
      await page.getByTestId('sentinel-genesis-threshold').click()
      await page.getByTestId('sentinel-threshold-option-3').click()
      await page.getByTestId('sentinel-genesis-participant-count').click()
      const participantCountOptions = page.locator(
        '[data-testid^="sentinel-participant-count-option-"]',
      )
      await expect(participantCountOptions).toHaveCount(3)
      await expect(
        page.getByTestId('sentinel-participant-count-option-2'),
      ).toHaveCount(0)
      await expect(
        page.getByTestId('sentinel-participant-count-option-3'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-participant-count-option-4'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-participant-count-option-5'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-participant-count-option-6'),
      ).toHaveCount(0)
      await page.getByTestId('sentinel-participant-count-option-5').click()
      await expect(
        page.getByTestId('sentinel-genesis-threshold'),
      ).toHaveAttribute('data-value', '3')
      await expect(
        page.getByTestId('sentinel-genesis-participant-count'),
      ).toHaveAttribute('data-value', '5')
      await page.getByTestId('sentinel-genesis-threshold').click()
      await page.getByTestId('sentinel-threshold-option-2').click()
      await expect(
        summaryColumn.getByTestId('sentinel-onboarding-summary-policy'),
      ).toContainText('2 OF 5 SHARES REQUIRED')
      await expect(
        actionsColumn.getByTestId('sentinel-onboarding-continue-devices'),
      ).toBeEnabled()
      await page.getByTestId('sentinel-onboarding-continue-devices').click()
      await expect(
        page.getByTestId('sentinel-genesis-response-input'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-genesis-authentication-instructions'),
      ).toContainText('Paste the signed response')
      await expect(
        page.getByTestId('sentinel-onboarding-roster-next'),
      ).toBeVisible({ timeout: UI_TIMEOUT_MS })
      await expect(vaultSummary).toHaveAttribute('data-layout', 'compact')
      await expect(nameSummaryCard).toBeVisible()
      await expect(nameSummaryCard).toContainText('Ordered Sentinel')
      await expect(nameSummaryCard).toBeDisabled()
      await expect(
        page.getByTestId('sentinel-onboarding-devices-remaining'),
      ).toContainText('4')
      await expect(page.getByTestId('sentinel-genesis-finalize')).toBeDisabled()
      await expect(
        actionsColumn.getByTestId('sentinel-genesis-finalize'),
      ).toBeVisible()
      const summaryDetails = summaryColumn.getByTestId(
        'sentinel-onboarding-summary-details',
      )
      const participantRequest = summaryColumn.getByTestId(
        'sentinel-genesis-request',
      )
      await expect(participantRequest).toBeVisible()
      const compactSummaryBox = await summaryDetails.boundingBox()
      const participantRequestBox = await participantRequest.boundingBox()
      const collectingSummaryBox = await vaultSummary.boundingBox()
      if (
        !compactSummaryBox ||
        !participantRequestBox ||
        !collectingSummaryBox
      ) {
        throw new Error('Sentinel collecting summary must have layout boxes')
      }
      expect(compactSummaryBox.height).toBeLessThan(90)
      expect(participantRequestBox.y - collectingSummaryBox.y).toBeLessThan(360)
      await expect(
        page.getByTestId('sentinel-genesis-participant-fields'),
      ).toBeVisible()
      await expect(
        page.getByTestId('sentinel-onboarding-progress'),
      ).toContainText('Add devices')
      const progressSteps = page
        .getByTestId('sentinel-onboarding-progress')
        .locator('li')
      await expect(progressSteps.nth(1)).toContainText('Define shares')
      await expect(progressSteps.nth(2)).toHaveAttribute('data-current', 'step')
      await expect(page.getByTestId('login-vault-name-input')).toHaveCount(0)
      await expect(page.getByTestId('replication-mode-select')).toHaveCount(0)
    },
  )

  test('renders the first screen from the bundled locale catalogs', async ({
    page,
  }) => {
    const start = page.getByTestId('first-vault-start')
    await continueToPathChooser(page)
    await expect(page.getByTestId('keyrings-hero')).toHaveCount(0)
    await expect(page.getByTestId('setup-header-vault')).toHaveCount(0)
    const title = start.getByRole('heading', { level: 1 })
    await expect(title).toHaveText('Keys, not accounts')
    const diagram = start.getByRole('figure')
    await checkSetupDiagram(diagram)
    const progress = start.getByRole('list', { name: 'Setup progress' })
    await expect(progress).toHaveCount(0)
    await expect(
      start.getByRole('button', { name: enLocale.first_run.create }),
    ).toHaveAccessibleDescription(enLocale.first_run.first_device_path)
    await expect(
      start.getByRole('button', { name: enLocale.first_run.already_use_nook }),
    ).toHaveAccessibleDescription(enLocale.first_run.second_device_prompt)
    await expect(page.getByTestId('login-paths')).toHaveCount(0)
    await expect(page.getByTestId('login-access-check-link')).toHaveCount(0)
    await expect(
      start.getByRole('button', { name: 'How Nook works' }),
    ).toBeVisible()

    await page.getByTestId('header-language-select').click()
    await page.getByTestId('header-language-option-ru').click()

    await expect(title).toHaveText('Ключи вместо аккаунтов')
    await expect(start.getByTestId('welcome-returning')).toHaveAccessibleName(
      ruLocale.first_run.already_use_nook,
    )
    await expect(
      start.getByTestId('welcome-returning'),
    ).toHaveAccessibleDescription(ruLocale.first_run.second_device_prompt)
    await expect(diagram).toContainText(ruLocale.first_run.guide.my_own_cloud)
    await expect(
      diagram.getByText(ruLocale.first_run.guide.cloud_examples, {
        exact: false,
      }),
    ).toBeHidden()
    await page.setViewportSize({ width: 320, height: 640 })
    const guide = ruLocale.first_run.guide
    for (const caption of [
      guide.my_device,
      guide.my_own_cloud,
      guide.another_device,
    ]) {
      const label = diagram.getByText(caption, { exact: true })
      await expect(label).toBeVisible()
      const fits = await label.evaluate((el) => {
        const range = document.createRange()
        range.selectNodeContents(el)
        const text = range.getBoundingClientRect()
        const button = el.closest('button')?.getBoundingClientRect()
        const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
        while (walker.nextNode()) {
          const node = walker.currentNode
          for (const word of (node.textContent ?? '').matchAll(/\S+/g)) {
            range.setStart(node, word.index)
            range.setEnd(node, word.index + word[0].length)
            if (range.getClientRects().length !== 1) return false
          }
        }
        return (
          !!button &&
          text.left >= Math.max(0, button.left) &&
          text.right <= Math.min(window.innerWidth, button.right)
        )
      })
      expect(fits, caption).toBe(true)
    }
    await expect(
      start.getByRole('list', { name: 'Ход настройки' }),
    ).toHaveCount(0)
    await expect(
      page.getByTestId('first-run-create-keyring-btn'),
    ).toHaveAccessibleName(ruLocale.first_run.create)
    await openReturningVaultRoutes(page)
    const returning = page.getByTestId('returning-vault-routes')
    const heading = returning.getByRole('heading', { level: 1 })
    await expect(heading).toHaveText(ruLocale.first_run.returning)
    await expect(page.getByTestId('setup-header-vault')).toHaveCount(0)
    await expect(
      returning.getByTestId('login-join-keyring-btn'),
    ).toHaveAccessibleName(ruLocale.first_run.path_add_device)
    await expect(
      returning.getByTestId('login-connect-storage-btn'),
    ).toHaveAccessibleName(ruLocale.first_run.path_recover)
  })

  test('creates a simple personal vault and keeps secret values out of app logs', async ({
    page,
  }) => {
    await createLocalVaultOnLogin(page, 'Simple personal architecture')
    await assertVaultReady(page)

    const key = uniqueSecretKey('architecture-simple')
    await addSecret(page, key, SIMPLE_SECRET_VALUE)

    await expect(
      page.getByTestId('secret-row').filter({ hasText: key }),
    ).toBeVisible()
    const prfOutput = await lastMockPrfOutput(page)
    expect(prfOutput.length).toBeGreaterThan(0)
    await assertAppLogsDoNotLeak(page, [SIMPLE_SECRET_VALUE, prfOutput])
  })

  test(
    'does not create a sentinel vault before its participant ceremony',
    SENTINEL_APP,
    async ({ page }) => {
      await continueToPathChooser(page)
      await page.getByTestId('get-started-path-sentinel').click()
      await page.getByTestId('sentinel-dashboard-terminal').click()
      const terminalDashboard = page.getByTestId('sentinel-terminal-dashboard')
      await expect(terminalDashboard).toBeVisible()
      await expect(terminalDashboard).toBeFocused()
      await expect(
        page.getByTestId('login-create-vault-chooser'),
      ).toHaveAttribute('data-sentinel-dashboard', 'terminal')
      await page.locator('[data-participant-count="16"]').click()
      await expect(
        page.getByTestId('sentinel-genesis-threshold'),
      ).toContainText('2 of 16')
      await page.getByTestId('sentinel-genesis-threshold').click()
      await expect(page.getByTestId('sentinel-genesis-start')).toBeVisible()
      await expect(page.getByTestId('vault-panel')).toHaveCount(0)
      await expect(page.getByTestId('login-connect-storage-btn')).toHaveCount(0)

      await page.getByTestId('sentinel-dashboard-back').click()
      await expect(page.getByTestId('sentinel-dashboard-choice')).toBeVisible()
      await expect(
        page.getByTestId('sentinel-dashboard-terminal'),
      ).toBeFocused()
    },
  )

  test('offers neither Sentinel nor an unrestricted join on the first screen', async ({
    page,
  }) => {
    await continueToPathChooser(page)
    await expect(page.getByTestId('first-vault-start')).toBeVisible()
    await expect(page.getByTestId('get-started-path-sentinel')).toHaveCount(0)
    await expect(page.getByTestId('get-started-path-join')).toHaveCount(0)
    await expect(page.getByTestId('login-enrollment-toggle')).toHaveCount(0)
  })

  test('sets up a passkey and keeps the vault on this device', async ({
    page,
  }) => {
    await continueToPathChooser(page)
    await openReturningVaultRoutes(page)
    await page.getByTestId('login-join-keyring-btn').click()
    await expect(page.getByTestId('join-this-device')).toBeVisible()
    await expect(page.getByTestId('join-this-device')).not.toContainText(
      /keyring/i,
    )
    await expect(page.getByTestId('enrollment-code-input')).toBeVisible()
    await page.getByTestId('join-back').click()
    await expect(page.getByTestId('login-join-keyring-btn')).toBeFocused()
    await page.getByTestId('returning-back').click()
    await expect(page.getByTestId('welcome-returning')).toBeFocused()
    await expect(page.getByTestId('first-vault-start')).toBeVisible()

    // The passkey makes the key; no vault exists until the keyring is settled.
    await page.getByRole('button', { name: enLocale.first_run.create }).click()
    const protect = page.getByTestId('first-run-protect-step')
    await expect(protect).toBeVisible()
    await expect(protect).not.toContainText(/keyring/i)
    await answerPasskeyPrompt(page)
    await passExtensionStep(page)
    const storage = page.getByTestId('first-run-storage-step')
    await expect(storage).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(page.getByTestId('login-vault-name-input')).toHaveCount(0)
    await storage.getByTestId('setup-open-vault').click()
    const vaultStep = page.getByTestId('first-run-vault-step')
    await expect(vaultStep.getByTestId('login-vault-name-input')).toHaveValue(
      'citadel',
    )
    await vaultStep.getByTestId('login-vault-name-input').fill('Personal')
    await vaultStep.getByTestId('login-create-device-vault-btn').click()
    await expect(page.getByTestId('keyring-protection')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('setup-prepare-invite')).toHaveCount(0)
  })

  test('opens participant response only from an owner invitation URL', async ({
    page,
  }) => {
    await createLocalVaultOnLogin(page)
    const ownerRequest = await signedSentinelInvitation()
    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, ownerRequest)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await expect(page.getByTestId('get-started-path-chooser')).toHaveCount(0)
    await expect(
      page.getByTestId('sentinel-genesis-share-request-input'),
    ).toHaveValue(ownerRequest)
    await expect(
      page.getByTestId('sentinel-genesis-connect-device'),
    ).toBeVisible()
    await page.goBack()
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toHaveCount(0)
    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, ownerRequest)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await page.getByTestId('create-vault-wizard-back').click()
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toHaveCount(0)
    await page.evaluate((request) => {
      history.pushState(
        {},
        '',
        `/vault#sentinel-request=${encodeURIComponent(request)}`,
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    }, ownerRequest)
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toBeVisible({ timeout: UI_TIMEOUT_MS })
    await page.getByTestId('sentinel-genesis-connect-device').click()
    await expect(
      page.getByTestId('sentinel-genesis-generated-response'),
    ).toHaveValue(/#sentinel-response=/, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('sentinel-genesis-finish-invitation').click()
    await expect(page.getByTestId('vault-panel')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(
      page.getByTestId('sentinel-genesis-participant-step'),
    ).toHaveCount(0)
  })

  test('disables providers that cannot satisfy shared replication', async ({
    page,
  }) => {
    await checkSharedReplicationProviders(page)

    // A fresh receiver needs an existing iCloud share. A sender can create one.
    await page.goto('/app/')
    await continueToPathChooser(page)
    await setLegacyReplicationForProviderTest(page, ReplicationType.Shared)
    await createLocalVaultOnLogin(page)
    await beginAddSyncProvider(page)
    await expect(page.getByTestId('provider-option-icloud')).toBeEnabled()
    await expect(page.getByTestId('provider-option-github')).toBeDisabled()
  })

  test('authorizes the joiner on the vault folder, issues a credential-free invite, and redeems it in a second browser', async ({
    browser,
    page,
  }) => {
    const driveStub = createLocalE2eGoogleDriveVaultStub(
      '',
      SHARED_PROVIDER.fileName,
    )
    await driveStub.install(page, {
      accessToken: SHARED_PROVIDER.accessToken,
      fileName: SHARED_PROVIDER.fileName,
    })

    await setLegacyReplicationForProviderTest(page, ReplicationType.Shared)
    await createLocalVaultOnLogin(page, 'Shared replication architecture')
    const sharedSecretKey = uniqueSecretKey('architecture-shared')
    await addSecret(page, sharedSecretKey, SHARED_SECRET_VALUE)
    await seedGithubSyncProvidersWhileUnlocked(
      page,
      [PERSONAL_ONLY_PROVIDER],
      0,
    )
    await seedOauthFileSyncProvidersWhileUnlocked(
      page,
      [SHARED_PROVIDER],
      driveStub,
      1,
    )

    await openStorageSettings(page)
    await expandSettingsSection(page, 'storage')
    // Providers mount the keyring; one this vault's mode cannot use is
    // listed as unavailable for it.
    await expect(
      page.getByTestId(`provider-capability-${PERSONAL_ONLY_PROVIDER.id}`),
    ).toContainText(/unavailable for this vault/i)
    // One it can use says nothing about it.
    await expect(
      page.getByTestId(`provider-capability-${SHARED_PROVIDER.id}`),
    ).toHaveCount(0)

    await openOnboardDevicePanel(page)
    await page.getByTestId('drive-share-person').click()
    const settings = page.getByTestId('invite-provider-settings')
    await expect(settings).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await settings.click()
    await expect(settings).toHaveAttribute('aria-expanded', 'true')
    await expect(
      page.getByTestId(`onboard-provider-${SHARED_PROVIDER.id}`),
    ).toBeChecked({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(
      page.getByTestId(`onboard-provider-${PERSONAL_ONLY_PROVIDER.id}`),
    ).toHaveCount(0)

    await settings.click()
    await expect(settings).toHaveAttribute('aria-expanded', 'false')
    // The invite names one of the vault folder's accounts. Until one is
    // picked, no link is issued.
    const accounts = page
      .getByTestId('onboard-device-panel')
      .getByTestId('authorized-accounts')
    const accountPicker = accounts.getByTestId('guided-account-picker')
    await expect(accountPicker).toBeVisible()
    await expect(
      accounts.getByTestId(
        `authorized-account-pick-${E2E_GOOGLE_ACCOUNT_EMAIL}`,
      ),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(
      accounts.getByTestId(`authorized-account-pick-${SHARED_JOINER_IDENTITY}`),
    ).toHaveCount(0)
    await expect(page.getByTestId('onboard-passphrase-input')).toHaveCount(0)
    await expect(page.getByTestId('onboard-device-submit')).toHaveCount(0)
    await expect(page.getByTestId('onboard-enrollment-result')).toHaveCount(0)

    // The invite only picks: the joiner's account is authorized on the Sync
    // page, and the invite then picks it.
    await openManagePage(page, ManagePage.Sync)
    const providerAccounts = page
      .getByTestId('storage-providers-section')
      .getByTestId('authorized-accounts')
    await providerAccounts
      .getByTestId('authorized-account-email-input')
      .fill(SHARED_JOINER_IDENTITY)
    await providerAccounts.getByTestId('authorized-account-add-btn').click()
    await expect(
      providerAccounts.getByTestId(
        `authorized-account-${SHARED_JOINER_IDENTITY}`,
      ),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await openOnboardDevicePanel(page)
    const [sharedFolder] = driveStub.getSharedFolders()
    if (!sharedFolder) throw new Error('shared Drive folder was not available.')
    expect(sharedFolder.id).toBe(e2eDriveFolderId(SHARED_PROVIDER.fileName))
    expect(sharedFolder.writers).toEqual([
      E2E_GOOGLE_ACCOUNT_EMAIL,
      SHARED_JOINER_IDENTITY,
    ])
    await page.getByTestId('drive-share-person').click()
    await pickOnboardInviteAccount(page, {
      inviteAccount: SHARED_JOINER_IDENTITY,
    })
    await page.getByTestId('onboard-customize-passphrase').click()
    await page.getByTestId('onboard-passphrase-input').fill(ONBOARD_PASSWORD)
    await page.getByTestId('onboard-device-submit').click()

    // Issuing seals the invite under the passphrase and publishes the keyring
    // log to every mount: enrollment work, waited on as every other invite
    // issue is (submitOnboardEnrollmentCode), and failing on its error.
    const issued = page.getByTestId('onboard-enrollment-result')
    const onboardError = page.getByTestId('onboard-error')
    await expect(issued.or(onboardError)).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(onboardError).toHaveCount(0)
    const linkInput = await showIssuedEnrollmentLink(page)
    // Issuing the invite grants nothing on Drive.
    expect(driveStub.getSharedFolders()).toEqual([sharedFolder])
    await expect
      .poll(() => driveStub.getEventFileCountForParent(sharedFolder.id), {
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      .toBeGreaterThan(0)
    const link = (await linkInput.inputValue()).trim()
    const code = enrollmentCodeFromLink(link)
    const envelope = requireRecord(
      parseJson(Buffer.from(code, 'base64url').toString('utf8')),
      'onboarding envelope',
    )

    expect(envelope.ct).toBeTruthy()
    expect(Object.hasOwn(envelope, 'password')).toBe(false)
    expect(Object.hasOwn(envelope, 'provider')).toBe(false)
    expect(JSON.stringify(envelope)).not.toContain(SHARED_PROVIDER.accessToken)
    expect(JSON.stringify(envelope)).not.toContain(ONBOARD_PASSWORD)
    await assertAppLogsDoNotLeak(page, [
      SHARED_PROVIDER.accessToken,
      PERSONAL_ONLY_PROVIDER.token,
      ONBOARD_PASSWORD,
      code,
      SHARED_SECRET_VALUE,
    ])

    const joinerContext = await createIsolatedContext(browser)
    const joiner = await joinerContext.newPage()
    try {
      await driveStub.install(joiner, {
        accessToken: SHARED_JOINER_TOKEN,
        accountEmail: SHARED_JOINER_IDENTITY,
        fileName: SHARED_PROVIDER.fileName,
      })
      await joiner.goto('/app/')
      await waitForVaultAppMount(joiner)
      await expect(
        joiner.getByTestId('login-create-vault-chooser'),
      ).toBeVisible({
        timeout: UI_TIMEOUT_MS,
      })
      // Joining protects this device without creating a separate local keyring.
      // A mistyped passphrase must leave the same invitation available to retry.
      const localLink = localizeAppLinkForE2e(joiner, link)
      await joiner.goto(localLink)
      await unlockInviteForCloud(joiner, 'incorrect-passphrase')
      const rejected = joiner.getByTestId('vault-error')
      await expect(rejected).toBeVisible()
      await expect(joiner.getByTestId('join-this-device')).toBeVisible()
      // The joiner already holds a provider for the same folder, signed in
      // as the invited account; the join reuses it.
      await seedUnscopedOauthFileProvidersForEnrollment(joiner, [
        {
          id: 'architecture-shared-joiner-provider',
          label: 'Joiner shared architecture drive',
          fileName: SHARED_PROVIDER.fileName,
          accessToken: SHARED_JOINER_TOKEN,
          account: e2eAccount(SHARED_JOINER_IDENTITY),
        },
      ])
      await joiner.goto('about:blank')
      await joiner.goto(localLink)
      await expect(joiner.getByTestId('join-this-device')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      await redeemKeyringEnrollmentCode(joiner, ONBOARD_PASSWORD)
      await expectKeyringMembers(page, 2)
      await openVaultAfterKeyringJoin(joiner)
      await assertVaultReady(joiner)
      const revealed = await revealSecretValue(joiner, sharedSecretKey)
      expect(revealed).toBe(SHARED_SECRET_VALUE)
      await assertAppLogsDoNotLeak(joiner, [
        SHARED_JOINER_TOKEN,
        ONBOARD_PASSWORD,
        code,
        SHARED_SECRET_VALUE,
      ])
    } catch (error) {
      await attachNookLogsForTest(joiner, test.info(), { print: true })
      throw error
    } finally {
      await joiner.close()
      await joinerContext.close()
    }
  })

  test('keeps the folder accounts unchanged when Drive refuses to authorize one', async ({
    page,
  }) => {
    const driveStub = createLocalE2eGoogleDriveVaultStub(
      '',
      SHARED_PROVIDER.fileName,
    )
    await driveStub.install(page, {
      accessToken: SHARED_PROVIDER.accessToken,
      fileName: SHARED_PROVIDER.fileName,
      sharedPermissionStatus: 403,
    })

    await setLegacyReplicationForProviderTest(page, ReplicationType.Shared)
    await createLocalVaultOnLogin(page, 'Refused shared grant architecture')
    await seedOauthFileSyncProvidersWhileUnlocked(
      page,
      [SHARED_PROVIDER],
      driveStub,
    )
    // The seeding helper installs its normal-success route after the initial
    // route. Reinstall the failure behavior last so Playwright dispatches the
    // permission request through the refused-grant scenario.
    await driveStub.install(page, {
      accessToken: SHARED_PROVIDER.accessToken,
      fileName: SHARED_PROVIDER.fileName,
      sharedPermissionStatus: 403,
    })
    await openOnboardDevicePanel(page)
    await page.getByTestId('drive-share-person').click()
    const accounts = page
      .getByTestId('onboard-device-panel')
      .getByTestId('authorized-accounts')
    await expect(accounts.getByTestId('authorized-accounts-list')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    // No grant form opens until someone explicitly chooses to add an account.
    await expect(
      accounts.getByTestId('authorized-account-email-input'),
    ).toHaveCount(0)
    await openManagePage(page, ManagePage.Sync)
    const providerAccounts = page
      .getByTestId('storage-providers-section')
      .getByTestId('authorized-accounts')
    await providerAccounts
      .getByTestId('authorized-account-email-input')
      .fill(SHARED_JOINER_IDENTITY)
    await providerAccounts.getByTestId('authorized-account-add-btn').click()

    await expect(
      providerAccounts.getByTestId('authorized-accounts-action-error'),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(
      providerAccounts.getByTestId(
        `authorized-account-${SHARED_JOINER_IDENTITY}`,
      ),
    ).toHaveCount(0)
    const [sharedFolder] = driveStub.getSharedFolders()
    if (!sharedFolder) throw new Error('shared Drive folder was not available.')
    expect(sharedFolder.writers).toEqual([E2E_GOOGLE_ACCOUNT_EMAIL])
    await expect(page.getByTestId('onboard-enrollment-result')).toHaveCount(0)
  })

  test.describe('mobile', () => {
    test.use({ viewport: { width: 390, height: 844 } })

    test('keeps mode and provider gates usable on narrow screens', async ({
      page,
    }) => {
      await continueToPathChooser(page)
      const start = page.getByTestId('first-vault-start')
      const copy = enLocale.first_run
      await expect(start.getByText(copy.first_device_path)).toBeVisible()
      for (const name of [copy.create, copy.already_use_nook]) {
        const button = start.getByRole('button', { name, exact: true })
        await expectWelcomeButtonFits(button, name)
      }
      expect(
        await start.evaluate((node) => node.scrollWidth <= node.clientWidth),
      ).toBe(true)
      await expect(page.getByTestId('mode-group-vault')).toHaveCount(0)
      await expect(page.getByTestId('mode-group-onboarding')).toHaveCount(0)
      await expect(
        page.getByTestId('mode-group-provider-capability'),
      ).toHaveCount(0)
      await checkSharedReplicationProviders(page)
    })
  })
})
