import type { Page } from '@playwright/test'
import { expect, test } from './fixtures'
import { activeVaultDatabase } from './helpers/active-vault-database'
import {
  connectLocalVault,
  saveApiKeyInVault,
  openStoreId,
  revealSecretValue,
  switchToVaultFromKeyrings,
  listLocalVaultEntries,
  listVaultEntriesInDatabase,
  createIsolatedContext,
  createFirstRunKey,
  expectStorageChoice,
  createFirstCloudVault,
  createFirstLocalVault,
  expectSetupLocked,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  installGoogleOAuthMock,
  installPasskeyMock,
  keepKeyringWithoutVault,
  keepVaultIdleLockDisabled,
  showKeyringCards,
  openKeyringsPage,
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

async function keyringCreationPending(page: Page): Promise<boolean> {
  const pending = await page.evaluate(() => {
    const vault = window.__nookVault
    if (!vault)
      return { ok: false as const, error: 'Vault runtime is not exposed' }
    const manager = vault.admitManager()
    return manager.isErr()
      ? { ok: false as const, error: manager.error.translationKey }
      : {
          ok: true as const,
          value: manager.value.local_keyring_creation_pending,
        }
  })
  if (!pending.ok) throw new Error(pending.error)
  return pending.value
}

/** Name a new keyring and reach its key step. */
async function startNewKeyring(page: Page, name: string): Promise<void> {
  await openKeyringsPage(page)
  await page.getByTestId('keyring-switcher').click()
  await page.getByTestId('keyring-new').click()
  await expect(page.getByTestId('new-keyring-name')).toBeVisible()
  await page.getByTestId('new-keyring-name-input').fill(name)
  await page.getByTestId('new-keyring-continue').click()
  await expect(page.getByTestId('new-keyring-key')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  // The passkey diagram names the keyring it opens.
  await expect(
    page.getByTestId('new-keyring-key').getByTestId('first-run-key-diagram'),
  ).toContainText(name)
}

test.describe('keyrings hub', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('nook_e2e_manual_passkey', 'true')
    })
    await installPasskeyMock(page)
    await connectLocalVault(page)
  })

  test('keeps the returning vault locked across phone and desktop layouts', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 708, height: 844 })
    await page.getByTestId('mobile-lock-btn').click()
    const unlock = page.getByTestId('mobile-returning-unlock')
    await expect(unlock).toBeInViewport()
    await page.getByTestId('header-mobile-tools-btn').click()
    await expect(page.getByTestId('delete-local-vault-button')).toBeVisible()
    await page.keyboard.press('Escape')
    await page.getByTestId('mobile-returning-switch').click()
    await expect(page.getByTestId('mobile-returning-sheet')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByTestId('mobile-returning-sheet')).toBeHidden()
    await page.setViewportSize({ width: 1280, height: 844 })
    await expect(unlock).toBeHidden()
    await expect(page.getByTestId('keyring-card')).toHaveAttribute(
      'data-status',
      'locked',
    )
    await page.setViewportSize({ width: 320, height: 700 })
    await expect(unlock).toBeInViewport()
    await expect(page.getByTestId('keyring-card')).toBeHidden()
    await expect(page.getByTestId('vault-panel')).toBeHidden()
  })

  test('cleans this browser from the locked keyring menu on a phone', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByTestId('mobile-lock-btn').click()
    await expect(page.getByTestId('mobile-returning-unlock')).toBeVisible()
    const database = await activeVaultDatabase(page)
    const vaults = await listVaultEntriesInDatabase(page, database)
    expect(vaults.length).toBeGreaterThan(0)
    await page.getByTestId('header-mobile-tools-btn').click()
    const cleanup = page.getByTestId('delete-local-vault-button')
    await expect(page.getByTestId('delete-local-vault-confirm')).toHaveCount(0)
    await cleanup.click()
    const cancel = page.getByTestId('delete-local-vault-cancel')
    await expect(cancel).toBeFocused()
    await cancel.press('Enter')
    await expect(cleanup).toBeFocused()
    await cleanup.click()
    await expect(
      page.getByTestId('delete-local-vault-confirmation'),
    ).toBeVisible()
    expect(await listVaultEntriesInDatabase(page, database)).toEqual(vaults)
    await Promise.all([
      page.waitForURL((url) => url.pathname === '/setup'),
      page.getByTestId('delete-local-vault-confirm').click(),
    ])
    expect(await listVaultEntriesInDatabase(page, database)).toEqual([])
  })

  test('locks and unlocks the keyring on its card', async ({ page }) => {
    await openKeyringsPage(page)
    const current = page.getByTestId('keyring-card')
    await expect(current).toHaveAttribute('data-status', 'unlocked')
    await page.getByTestId('header-lock-vault-btn').click()
    await expect(page.getByTestId('login-gate')).toBeVisible({
      timeout: UI_TIMEOUT_MS,
    })
    await expect(current).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(current.getByTestId('keyring-vault-row')).toBeVisible()

    // Locked, the card cannot tell what protects the keyring: no checklist.
    await expect(current.getByTestId('keyring-protection-toggle')).toHaveCount(
      0,
    )

    // Unlock shows unfinished setup as one closed row, without opening a
    // vault; the row opens the checklist.
    await current.getByTestId('keyring-unlock').click()
    await expect(current).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page.getByTestId('login-gate')).toBeVisible()
    const setup = current.getByTestId('keyring-protection-toggle')
    await expect(setup).toContainText('0 of 3 done')
    await expect(setup).toHaveAttribute('aria-expanded', 'false')
    const panel = current.getByTestId('keyring-protection')
    await expect(panel).toHaveCount(0)
    await setup.click()
    await expect(setup).toHaveAttribute('aria-expanded', 'true')
    await expect(panel.getByTestId('keyring-protection-risk')).toHaveText(
      enLocale.identity_protection.risk_local,
    )
    await expect(panel.getByTestId('keyring-protection-import')).toBeEnabled()
    await panel.getByTestId('keyring-protection-close').click()
    await expect(setup).toBeFocused()
    await expect(setup).toHaveAttribute('aria-expanded', 'false')
    await expect(panel).toHaveCount(0)
    await setup.click()
    await expect(panel).toBeVisible()
    await setup.click()
    await expect(panel).toHaveCount(0)
    await current.getByTestId('keyring-lock').click()
    await expect(current).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })

    // A locked card keeps only its header and vaults: the keyring panel and
    // New vault return once the keyring is unlocked.
    await expect(current.getByTestId('keyring-overview-toggle')).toHaveCount(0)
    await expect(current.getByTestId('keyring-new-vault')).toHaveCount(0)
    await current.getByTestId('keyring-unlock').click()
    await expect(current).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(setup).toHaveAttribute('aria-expanded', 'false')
    await setup.click()
    await expect(panel).toBeVisible()
    await current.getByTestId('keyring-overview-toggle').click()
    await expect(panel).toHaveCount(0)
    await expect(page.getByTestId('keyring-overview')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(page).toHaveURL(/\/identity$/)
  })

  test('an unlocked keyring opens cloud setup for its existing local vault', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await openKeyringsPage(page)
    await page.getByTestId('header-lock-vault-btn').click()
    const card = page.getByTestId('keyring-card')
    await expect(card).toHaveAttribute('data-status', 'locked')
    await card.getByTestId('keyring-unlock').click()
    await card.getByTestId('keyring-protection-toggle').click()
    await card.getByTestId('keyring-protection-action').click()
    await expect(page.getByTestId('setup-cloud-overview')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('setup-back-to-ready').click()
    await expect(card.getByTestId('keyring-protection-toggle')).toBeVisible()
    expect(await openStoreId(page)).toBe(savedId)
  })

  test('opens password import for the only local vault from the unlocked checklist', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await openKeyringsPage(page)
    await page.getByTestId('header-lock-vault-btn').click()
    const card = page.getByTestId('keyring-card')
    await expect(card).toHaveAttribute('data-status', 'locked')
    await card.getByTestId('keyring-unlock').click()
    const setup = card.getByTestId('keyring-protection-toggle')
    await expect(setup).toHaveAttribute('aria-expanded', 'false', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await setup.click()
    await expect(setup).toHaveAttribute('aria-expanded', 'true')
    await card.getByTestId('keyring-protection-import').click()
    await expect(page.getByTestId('vault-import-export-section')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(await openStoreId(page)).toBe(savedId)
    await expect(page).toHaveURL(/\/vault\/import\?from=keyring$/)
    await page.getByTestId('page-bar-back').click()
    await expect(page).toHaveURL(/\/identities$/)
    await expect(setup).toBeVisible()
  })

  test('switches between same-name keyrings using their fingerprints and separate keys', async ({
    page,
  }) => {
    const savedId = await openStoreId(page)
    await saveApiKeyInVault(page, 'Original note', 'Kept in the original vault')
    await openKeyringsPage(page)
    const active = page.getByTestId('keyring-card')
    const switcher = page.getByTestId('keyring-switcher')
    const label = active.getByTestId('keyring-card-label')
    const fingerprint = active
      .getByTestId('keyring-card-words')
      .locator('span')
      .last()
    const name = await label.innerText()
    const firstWords = await fingerprint.innerText()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')

    await startNewKeyring(page, name)
    await page.getByTestId('device-protection-setup-btn').click()
    await expect(page.getByTestId('new-keyring-ready')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await page.getByTestId('new-keyring-later').click()

    const options = page.getByTestId('keyring-switch-option')
    await expect(switcher).toHaveAttribute('aria-expanded', 'false', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveCount(1)
    await expect(active).toHaveAttribute('data-status', 'unlocked')
    await expect(label).toHaveText(name)
    await expect(active.getByTestId('keyring-card-keys')).toContainText(
      enLocale.workspace.key_kind_passkey,
    )
    await expect(active.getByTestId('keyring-vault-row')).toHaveCount(0)
    const secondWords = await fingerprint.innerText()
    expect(secondWords).not.toBe(firstWords)
    await switcher.click()
    await expect(options).toHaveCount(2)
    const firstOption = options.filter({ hasText: firstWords })
    const secondOption = options.filter({ hasText: secondWords })
    await expect(firstOption).toContainText(name)
    await expect(secondOption).toContainText(name)
    await expect(firstOption).toContainText(enLocale.workspace.status_inactive)
    await expect(secondOption).toContainText(enLocale.workspace.status_unlocked)

    await expect(secondOption).toHaveAttribute('aria-pressed', 'true')
    await expect(firstOption).toHaveAttribute('aria-pressed', 'false')
    await firstOption.click()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')
    await expect(fingerprint).toHaveText(firstWords, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.getByTestId('keyring-vault-row')).toHaveCount(1)
    await switcher.click()
    await expect(firstOption).toHaveAttribute('aria-pressed', 'true')
    await expect(secondOption).toContainText(enLocale.workspace.status_inactive)

    // Dismissing the switch's passkey prompt leaves the selected card locked.
    await page.evaluate(() =>
      localStorage.setItem('nook_e2e_passkey_mode', 'cancel'),
    )
    await secondOption.click()
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')
    await expect(fingerprint).toHaveText(secondWords, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active).toHaveAttribute('data-status', 'locked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.getByTestId('keyring-card-status')).toContainText(
      enLocale.workspace.status_locked,
    )
    await expect(active.getByTestId('keyring-vault-row')).toHaveCount(0)
    await expect(page.getByTestId('login-access-sheet')).toHaveCount(0)
    await expect(page.getByTestId('login-vault-picker')).toHaveCount(0)
    const retry = active.getByTestId('keyring-unlock')
    await expect(retry).toBeEnabled()
    await page.evaluate(() => localStorage.removeItem('nook_e2e_passkey_mode'))
    await retry.click()
    await expect(active).toHaveAttribute('data-status', 'unlocked', {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await expect(active.locator('input[type="password"]')).toHaveCount(0)
    await switcher.click()
    await expect(secondOption).toContainText(enLocale.workspace.status_unlocked)
    await page.keyboard.press('Escape')
    await expect(switcher).toHaveAttribute('aria-expanded', 'false')

    await switcher.click()
    await firstOption.click()
    await expect(fingerprint).toHaveText(firstWords)
    await expect(active).toHaveAttribute('data-status', 'unlocked')
    await switchToVaultFromKeyrings(page, savedId)
    expect(await revealSecretValue(page, 'Original note')).toBe(
      'Kept in the original vault',
    )
  })

  test('drops a prepared keyring when its key step is left', async ({
    page,
  }) => {
    await startNewKeyring(page, 'Cancelled')
    await page.evaluate(() => {
      localStorage.setItem('nook_e2e_passkey_mode', 'delayed-cancel')
    })
    await page.getByTestId('device-protection-setup-btn').click()
    await page.getByTestId('new-keyring-back').click()
    await expect(page.getByTestId('new-keyring-name')).toBeVisible()
    await expect.poll(() => keyringCreationPending(page)).toBe(false)
    await page.evaluate(() => {
      localStorage.removeItem('nook_e2e_passkey_mode')
    })
    await page.getByTestId('new-keyring-cancel').click()
    await expect(page.getByTestId('keyring-card')).toHaveCount(1, {
      timeout: UI_TIMEOUT_MS,
    })
    await page.getByTestId('keyring-switcher').click()
    await expect(
      page
        .getByTestId('keyring-switch-option')
        .filter({ hasText: 'Cancelled' }),
    ).toHaveCount(0)
    await expect(page.getByTestId('keyring-new')).toBeVisible()
  })
})

test.describe('a keyring without a vault', () => {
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
    await expectStorageChoice(page)
    await createFirstLocalVault(page, 'Reopened vault')
  })

  test('a protected device can reopen before its first vault is created', async ({
    page,
  }) => {
    // It stands on its own card with no vault, not on the first screen.
    const solo = await keepKeyringWithoutVault(page)
    await expect(page.getByTestId('first-vault-start')).toHaveCount(0)
    await expect(solo.getByTestId('keyring-vault-row')).toHaveCount(0)
    // Its overview and pages open with no vault: they act on the keyring.
    await solo.getByTestId('keyring-overview-toggle').click()
    const overview = page.getByTestId('keyring-overview')
    await expect(overview).toBeVisible()
    await overview.getByTestId('overview-open-devices').first().click()
    const devicesPage = page.locator(
      '[data-testid="keyring-page"][data-page="devices"]',
    )
    await expect(devicesPage.getByTestId('vault-devices-panel')).toBeVisible()
    await expect(page.getByTestId('authenticated-shell')).toHaveCount(0)
    await page.getByTestId('keyring-page-back').click()
    await expect(overview).toBeVisible()
    await overview.getByTestId('keyring-action-add-sync').click()
    await expect(
      page
        .locator('[data-testid="keyring-page"][data-page="sync"]')
        .getByTestId('storage-providers-section'),
    ).toBeVisible()
    await page.getByTestId('keyring-page-back').click()
    await expect(overview).toBeVisible()

    // New vault on the card creates one whenever it is wanted.
    await solo.getByTestId('keyring-new-vault').click()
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
    const solo = await keepKeyringWithoutVault(page)

    await solo.getByTestId('keyring-overview-toggle').click()
    const overview = page.getByTestId('keyring-overview')
    await overview.getByTestId('keyring-action-add-sync').click()
    await page.getByTestId('provider-option-oauth-file').click()
    await page.getByTestId('google-sign-in-btn').click()
    await waitForGoogleOAuthSignedIn(page)
    await page.getByTestId('connect-provider-btn').click()

    // Setup ends on the hub, saying the keyring is set up and synced; no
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
    await showKeyringCards(page)
    await solo.getByTestId('keyring-overview-toggle').click()
    await expect(
      overview.getByTestId('keyring-panel-provider-oauth-file'),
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
    await expect(owner.getByTestId('drive-add-my-device')).toBeEnabled(timeout)
    await target.stub.install(page, { accessToken: target.pat })
    await connectLocalVault(page)
    await keepVaultIdleLockDisabled(page)
    const savedId = await openStoreId(page)
    await saveApiKeyInVault(page, 'Held locally', 'Unrelated local secret')
    await openKeyringsPage(page)
    const card = page.getByTestId('keyring-card')
    const firstId = await card.getAttribute('data-keyring-id')
    if (!firstId) throw new Error('Expected existing keyring')
    const menu = page.getByTestId('keyring-switcher')
    await menu.click()
    await expect(page.getByTestId('keyring-new')).toHaveAccessibleName(
      enLocale.workspace.create_identity,
    )
    const join = page.getByTestId('keyring-recover')
    await expect(join).toHaveAccessibleName(enLocale.workspace.join_identity)
    await join.click()
    await page.getByTestId('provider-option-oauth-file').click()
    await page.getByTestId('google-sign-in-btn').click()
    const listed = page.getByTestId('provider-keyring')
    await listed.locator('[data-decision="askToJoin"]').click()
    await page.getByTestId('device-protection-unlock-btn').click()
    await expect(page.getByTestId('new-keyring-key')).toBeVisible(timeout)
    await page.getByTestId('device-protection-setup-btn').click()
    const request = page.getByTestId('first-run-join-step')
    await expect(request).toBeVisible(timeout)
    await expect(request.getByTestId('first-run-join-check')).toBeEnabled(
      timeout,
    )
    await request.getByTestId('first-run-join-back').click()
    await menu.click()
    const original = page
      .getByTestId('keyring-switch-option')
      .and(page.locator(`[data-keyring-id="${firstId}"]`))
    await original.click()
    await expect(card).toHaveAttribute('data-keyring-id', firstId, timeout)
    await expect(card).toHaveAttribute('data-status', 'unlocked', timeout)
    await switchToVaultFromKeyrings(page, savedId)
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
