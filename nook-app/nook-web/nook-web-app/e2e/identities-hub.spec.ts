import type { Page } from '@playwright/test'
import { expect, test } from './fixtures'
import {
  connectLocalVault,
  saveApiKeyInVault,
  openStoreId,
  revealSecretValue,
  switchToVaultFromIdentities,
  listLocalVaultEntries,
  createIsolatedContext,
  createFirstRunKey,
  createFirstCloudVault,
  createFirstLocalVault,
  expectSetupLocked,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  installGoogleOAuthMock,
  installPasskeyMock,
  keepIdentityWithoutVault,
  keepVaultIdleLockDisabled,
  showIdentityCards,
  openIdentitiesPage,
  openVaultRow,
  UI_TIMEOUT_MS,
  waitForGoogleOAuthSignedIn,
} from './helpers'
import {
  E2eSyncProviderId,
  createSyncTarget,
  installSyncRemote,
} from './sync-provider'
import { en as enLocale } from '../tests/fixtures/locales'

const SECOND_PIN = '246810'

async function identityCreationPending(page: Page): Promise<boolean> {
  const pending = await page.evaluate(() => {
    const vault = window.__nookVault
    if (!vault)
      return { ok: false as const, error: 'Vault runtime is not exposed' }
    const manager = vault.admitManager()
    return manager.isErr()
      ? { ok: false as const, error: manager.error.translationKey }
      : {
          ok: true as const,
          value: manager.value.local_identity_creation_pending,
        }
  })
  if (!pending.ok) throw new Error(pending.error)
  return pending.value
}

/** Name a new identity and reach its key step. */
async function startNewIdentity(page: Page, name: string): Promise<void> {
  await openIdentitiesPage(page)
  await page.getByTestId('identity-switcher').click()
  await page.getByTestId('identity-new').click()
  await expect(page.getByTestId('new-identity-name')).toBeVisible()
  await page.getByTestId('new-identity-name-input').fill(name)
  await page.getByTestId('new-identity-continue').click()
  await expect(page.getByTestId('new-identity-key')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  // The passkey diagram names the identity it opens.
  await expect(
    page.getByTestId('new-identity-key').getByTestId('first-run-key-diagram'),
  ).toContainText(name)
}

/** Give the identity a PIN, as a browser without passkeys would. */
async function protectWithPin(page: Page): Promise<void> {
  await page.evaluate(() => {
    localStorage.setItem('nook_e2e_passkey_mode', 'unavailable')
  })
  await page.getByTestId('device-protection-setup-btn').click()
  await expect(page.getByTestId('device-protection-pin-input')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await page.getByTestId('device-protection-pin-input').fill(SECOND_PIN)
  await page.getByTestId('device-protection-pin-confirm').fill(SECOND_PIN)
  await page.getByTestId('device-protection-pin-setup-btn').click()
  await page.evaluate(() => {
    localStorage.removeItem('nook_e2e_passkey_mode')
  })
}

test.describe('identities hub', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await installPasskeyMock(page)
    await connectLocalVault(page)
  })

  test('cleans this browser from the locked keyring menu on a phone', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 })
    await openIdentitiesPage(page)
    await page.getByTestId('header-mobile-tools-btn').click()
    await page.getByTestId('header-mobile-lock-vault-btn').click()
    await expect(page.getByTestId('identity-card')).toHaveAttribute(
      'data-status',
      'locked',
    )
    const vaults = await listLocalVaultEntries(page)
    expect(vaults.length).toBeGreaterThan(0)
    await page.getByTestId('identity-switcher').click()
    await page.getByTestId('keyring-more-options').click()
    const cleanup = page.getByRole('button', {
      name: enLocale.settings.cleanup,
      exact: true,
    })
    await cleanup.click()
    // Closing the menu cancels the pending cleanup.
    await page.getByTestId('keyring-more-options').click()
    expect(await listLocalVaultEntries(page)).toEqual(vaults)
    await page.getByTestId('keyring-more-options').click()
    await cleanup.click()
    await Promise.all([
      page.waitForURL((url) => url.pathname === '/setup'),
      page.getByTestId('delete-local-vault-confirm').click(),
    ])
    expect(await listLocalVaultEntries(page)).toEqual([])
  })

  test('locks and unlocks the identity on its card', async ({ page }) => {
    await openIdentitiesPage(page)
    const current = page.getByTestId('identity-card')
    await expect(current).toHaveAttribute('data-status', 'unlocked')
    await page.getByTestId('header-lock-vault-btn').click()
    await expect(page.getByTestId('login-gate')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(current).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(current.getByTestId('identity-vault-row')).toBeVisible()

    // Locked, the card cannot tell what protects the identity: no checklist.
    await expect(current.getByTestId('identity-protection-toggle')).toHaveCount(
      0,
    )

    // Unlock shows unfinished setup without opening a vault.
    await current.getByTestId('identity-unlock').click()
    await expect(current).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('login-gate')).toBeVisible()
    const setup = current.getByTestId('identity-protection-toggle')
    await expect(setup).toContainText('0 of 3 done')
    await expect(setup).toHaveAttribute('aria-expanded', 'true')
    const panel = current.getByTestId('identity-protection')
    await expect(panel.getByTestId('identity-protection-risk')).toHaveText(
      enLocale.identity_protection.risk_local,
    )
    await expect(panel.getByTestId('identity-protection-import')).toBeEnabled()
    await panel.getByTestId('identity-protection-close').click()
    await expect(setup).toHaveAttribute('aria-expanded', 'false')
    await expect(panel).toHaveCount(0)
    await setup.click()
    await expect(panel).toBeVisible()
    await setup.click()
    await expect(panel).toHaveCount(0)
    await current.getByTestId('identity-lock').click()
    await expect(current).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    // A locked card keeps only its header and vaults: the identity panel and
    // New vault return once the identity is unlocked.
    await expect(current.getByTestId('identity-overview-toggle')).toHaveCount(0)
    await expect(current.getByTestId('identity-new-vault')).toHaveCount(0)
    await current.getByTestId('identity-unlock').click()
    await expect(current).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(setup).toHaveAttribute('aria-expanded', 'true')
    await current.getByTestId('identity-overview-toggle').click()
    await expect(panel).toHaveCount(0)
    await expect(page.getByTestId('identity-overview')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/identity$/)
  })

  test('an unlocked keyring opens cloud setup for its existing local vault', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await openIdentitiesPage(page)
    await page.getByTestId('header-lock-vault-btn').click()
    const card = page.getByTestId('identity-card')
    await expect(card).toHaveAttribute('data-status', 'locked')
    await card.getByTestId('identity-unlock').click()
    await card.getByTestId('identity-protection-action').click()
    await expect(page.getByTestId('setup-cloud-overview')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('setup-back-to-ready').click()
    await expect(card.getByTestId('identity-protection')).toBeVisible()
    expect(await openStoreId(page)).toBe(savedId)
  })

  test('opens password import for the only local vault from the unlocked checklist', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await openIdentitiesPage(page)
    await page.getByTestId('header-lock-vault-btn').click()
    const card = page.getByTestId('identity-card')
    await expect(card).toHaveAttribute('data-status', 'locked')
    await card.getByTestId('identity-unlock').click()
    await expect(
      card.getByTestId('identity-protection-toggle'),
    ).toHaveAttribute('aria-expanded', 'true', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await card.getByTestId('identity-protection-import').click()
    await expect(page.getByTestId('vault-import-export-section')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(await openStoreId(page)).toBe(savedId)
    await expect(page).toHaveURL(/\/vault\/import\?from=keyring$/)
    await page.getByTestId('page-bar-back').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(card.getByTestId('identity-protection')).toBeVisible()
  })

  test('switches between same-name keyrings using their fingerprints and separate keys', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await saveApiKeyInVault(page, 'Original note', 'Kept in the original vault')
    await openIdentitiesPage(page)
    const active = page.getByTestId('identity-card')
    const switcher = page.getByTestId('identity-switcher')
    const label = active.getByTestId('identity-card-label')
    const fingerprint = active
      .getByTestId('identity-card-words')
      .locator('span')
      .last()
    const name = await label.innerText()
    const passkeyWords = await fingerprint.innerText()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')

    await startNewIdentity(page, name)
    await protectWithPin(page)
    await expect(page.getByTestId('new-identity-ready')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('new-identity-later').click()

    const options = page.getByTestId('identity-switch-option')
    await expect(switcher).toHaveAttribute('aria-expanded', 'false', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveCount(1)
    await expect(active).toHaveAttribute('data-status', 'unlocked')
    await expect(label).toHaveText(name)
    await expect(active.getByTestId('identity-card-keys')).toContainText('PIN')
    await expect(active.getByTestId('identity-vault-row')).toHaveCount(0)
    const pinWords = await fingerprint.innerText()
    expect(pinWords).not.toBe(passkeyWords)
    await switcher.click()
    await expect(options).toHaveCount(2)
    const passkeyOption = options.filter({ hasText: passkeyWords })
    const pinOption = options.filter({ hasText: pinWords })
    await expect(passkeyOption).toContainText(name)
    await expect(pinOption).toContainText(name)
    await expect(passkeyOption).toContainText(
      enLocale.workspace.status_inactive,
    )
    await expect(pinOption).toContainText(enLocale.workspace.status_unlocked)

    await expect(pinOption).toHaveAttribute('aria-pressed', 'true')
    await expect(passkeyOption).toHaveAttribute('aria-pressed', 'false')
    await passkeyOption.click()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')
    await expect(fingerprint).toHaveText(passkeyWords, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.getByTestId('identity-vault-row')).toHaveCount(1)
    await switcher.click()
    await expect(passkeyOption).toHaveAttribute('aria-pressed', 'true')
    await expect(pinOption).toContainText(enLocale.workspace.status_inactive)

    await pinOption.click()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')
    await expect(fingerprint).toHaveText(pinWords, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.getByTestId('identity-card-status')).toContainText(
      enLocale.workspace.status_locked,
    )
    await expect(active.getByTestId('identity-vault-row')).toHaveCount(0)
    await expect(page.getByTestId('login-access-sheet')).toHaveCount(0)
    await expect(page.getByTestId('login-vault-picker')).toHaveCount(0)
    await active.getByTestId('identity-unlock').click()
    await active.getByTestId('card-pin-input').fill(SECOND_PIN)
    await active.getByTestId('card-pin-submit').click()
    await expect(active).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.getByTestId('card-pin-unlock')).toHaveCount(0)
    await switcher.click()
    await expect(pinOption).toContainText(enLocale.workspace.status_unlocked)
    await page.keyboard.press('Escape')
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')

    await switcher.click()
    await passkeyOption.click()
    await expect(active).toHaveAttribute('data-status', 'unlocked')
    await switchToVaultFromIdentities(page, savedId)
    expect(await revealSecretValue(page, 'Original note')).toBe(
      'Kept in the original vault',
    )
  })

  test('drops a prepared identity when its key step is left', async ({
    page,
  }) => {
    await startNewIdentity(page, 'Cancelled')
    await page.evaluate(() => {
      localStorage.setItem('nook_e2e_passkey_mode', 'delayed-cancel')
    })
    await page.getByTestId('device-protection-setup-btn').click()
    await page.getByTestId('new-identity-back').click()
    await expect(page.getByTestId('new-identity-name')).toBeVisible()
    await expect.poll(() => identityCreationPending(page)).toBe(false)
    await page.evaluate(() => {
      localStorage.removeItem('nook_e2e_passkey_mode')
    })
    await page.getByTestId('new-identity-cancel').click()
    await expect(page.getByTestId('identity-card')).toHaveCount(1, {
      timeout: UI_TIMEOUT_MS,
    })
    await page.getByTestId('identity-switcher').click()
    await expect(
      page
        .getByTestId('identity-switch-option')
        .filter({ hasText: 'Cancelled' }),
    ).toHaveCount(0)
    await expect(page.getByTestId('identity-new')).toBeVisible()
  })
})

test.describe('an identity without a vault', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await installPasskeyMock(page)
  })

  test('resumes a protected device at the storage choice after a reload', async ({
    page,
  }) => {
    await page.goto('/app/')
    await createFirstRunKey(page)
    await page.reload()
    const unlock = await expectSetupLocked(page)
    await expect(page.getByTestId('login-vault-name-input')).toHaveCount(0)
    await expect(page.getByTestId('setup-resume-vault')).toHaveCount(0)
    await unlock.click()
    await expect(page.getByTestId('first-run-storage-step')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await createFirstLocalVault(page, 'Reopened vault')
  })

  test('a protected device can reopen before its first vault is created', async ({
    page,
  }) => {
    // It stands on its own card with no vault, not on the first screen.
    const solo = await keepIdentityWithoutVault(page)
    await expect(page.getByTestId('first-vault-start')).toHaveCount(0)
    await expect(solo.getByTestId('identity-vault-row')).toHaveCount(0)
    // Its overview and pages open with no vault: they act on the identity.
    await solo.getByTestId('identity-overview-toggle').click()
    const overview = page.getByTestId('identity-overview')
    await expect(overview).toBeVisible()
    await overview.getByTestId('overview-open-devices').click()
    const devicesPage = page.locator(
      '[data-testid="identity-page"][data-page="devices"]',
    )
    await expect(devicesPage.getByTestId('vault-devices-panel')).toBeVisible()
    await expect(page.getByTestId('authenticated-shell')).toHaveCount(0)
    await page.getByTestId('identity-page-back').click()
    await expect(overview).toBeVisible()
    await overview.getByTestId('identity-action-add-sync').click()
    await expect(
      page
        .locator('[data-testid="identity-page"][data-page="sync"]')
        .getByTestId('storage-providers-section'),
    ).toBeVisible()
    await page.getByTestId('identity-page-back').click()
    await expect(overview).toBeVisible()

    // New vault on the card creates one whenever it is wanted.
    await solo.getByTestId('identity-new-vault').click()
    await page.getByTestId('login-vault-name-input').fill('Later')
    await page.getByTestId('login-create-additional-vault-btn').click()
    await expect(
      openVaultRow(page).or(page.getByTestId('vault-panel')).first(),
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
  })

  test('adds Google Drive with no vault, and Drive is listed as its provider', async ({
    page,
  }) => {
    const target = createSyncTarget(
      '',
      'vaultless-drive',
      E2eSyncProviderId.File,
    )
    await installSyncRemote(page, target)
    await installGoogleOAuthMock(page, target.pat)
    const solo = await keepIdentityWithoutVault(page)

    await solo.getByTestId('identity-overview-toggle').click()
    const overview = page.getByTestId('identity-overview')
    await overview.getByTestId('identity-action-add-sync').click()
    await page.getByTestId('provider-option-oauth-file').click()
    await page.getByTestId('google-sign-in-btn').click()
    await waitForGoogleOAuthSignedIn(page)
    await page.getByTestId('connect-provider-btn').click()

    // Setup ends on the hub, saying the identity is set up and synced; no
    // vault opened for it, and its overview lists Drive.
    await expect(
      page.getByText(
        enLocale.provider_identities.set_up_here.replace(
          '{identity}',
          enLocale.first_run.name_placeholder,
        ),
      ),
      // Said once the keyring's log is synced to Drive.
    ).toBeVisible({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await expect(page.getByTestId('authenticated-shell')).toHaveCount(0)
    await showIdentityCards(page)
    await solo.getByTestId('identity-overview-toggle').click()
    await expect(
      overview.getByTestId('identity-panel-provider-oauth-file'),
    ).toBeVisible()
  })
})

test('requests a second keyring from the switcher while preserving the first vault', async ({
  page,
  browser,
}) => {
  const target = createSyncTarget('', 'switcher-join', E2eSyncProviderId.File)
  const context = await createIsolatedContext(browser)
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  try {
    const owner = await context.newPage()
    await target.stub.install(owner, { accessToken: target.pat })
    await owner.goto('/app/')
    await createFirstRunKey(owner)
    await owner.getByTestId('setup-start-cloud').click()
    await owner.getByTestId('provider-option-oauth-file').click()
    await createFirstCloudVault(owner, 'Other keyring')
    await expect(owner.getByTestId('guided-account-picker')).toBeEnabled(
      timeout,
    )
    await target.stub.install(page, { accessToken: target.pat })
    await connectLocalVault(page)
    await keepVaultIdleLockDisabled(page)
    const savedId = await openStoreId(page)
    await saveApiKeyInVault(page, 'Held locally', 'Unrelated local secret')
    await openIdentitiesPage(page)
    const card = page.getByTestId('identity-card')
    const firstId = await card.getAttribute('data-identity-id')
    if (!firstId) throw new Error('Expected existing keyring')
    const menu = page.getByTestId('identity-switcher')
    await menu.click()
    await expect(page.getByTestId('identity-new')).toHaveAccessibleName(
      enLocale.workspace.create_identity,
    )
    const join = page.getByTestId('identity-recover')
    await expect(join).toHaveAccessibleName(enLocale.workspace.join_identity)
    await join.click()
    await page.getByTestId('provider-option-oauth-file').click()
    await page.getByTestId('google-sign-in-btn').click()
    const listed = page.getByTestId('provider-identity')
    await listed.locator('[data-decision="askToJoin"]').click()
    await page.getByTestId('device-protection-unlock-btn').click()
    await expect(page.getByTestId('new-identity-key')).toBeVisible(timeout)
    await protectWithPin(page)
    const request = page.getByTestId('first-run-join-step')
    await expect(request).toBeVisible(timeout)
    await expect(request.getByTestId('first-run-join-check')).toBeEnabled(
      timeout,
    )
    await request.getByTestId('first-run-join-back').click()
    await menu.click()
    const original = page
      .getByTestId('identity-switch-option')
      .and(page.locator(`[data-identity-id="${firstId}"]`))
    await original.click()
    await expect(card).toHaveAttribute('data-identity-id', firstId, timeout)
    await expect(card).toHaveAttribute('data-status', 'unlocked', timeout)
    await switchToVaultFromIdentities(page, savedId)
    expect(await revealSecretValue(page, 'Held locally')).toBe(
      'Unrelated local secret',
    )
    expect(
      (await listLocalVaultEntries(page)).map((entry) => entry.store_id),
    ).toEqual([savedId])
  } finally {
    await context.close()
  }
})
