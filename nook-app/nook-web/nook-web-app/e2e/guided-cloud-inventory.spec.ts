import { watchDriveSetup, watchDriveWrites } from './incremental-sync-requests'
import { checkDiagramTitle } from './helpers/setup-diagram'
import type { Route } from '@playwright/test'
import { ok } from 'node:assert/strict'
import { test, expect, type Page } from './fixtures'
import { en as enLocale } from '../tests/fixtures/locales'
import {
  addSecret,
  createFirstRunKey,
  expectStorageChoice,
  nameFirstVault,
  reconnectSyncVault,
  createFirstCloudVault,
  keepVaultIdleLockDisabled,
  seedStandardDevice,
  expectSetupLocked,
  disableLoginAutoUnlock,
  addRecoveryPassphrase,
  openLoginProviderSetup,
  recoverListedKeyringWithWords,
  connectGoogleDriveGenesisDevice,
  createIsolatedContext,
  createLocalVaultOnLogin,
  disableVaultIdleLock,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  listLocalVaultEntries,
  openCloudSetupFromKeyring,
  openKeyringsPage,
  openVaultPage,
  switchToVaultFromKeyrings,
  openStoreId,
  revealSecretValue,
  saveApiKeyInVault,
  syncKeyringNow,
} from './helpers'
import {
  createSyncTarget,
  E2eSyncProviderId,
  type LocalFileSyncE2eTarget,
  waitForSyncRemoteState,
} from './sync-provider'

function localBackupName(label: string): string {
  const inventory = enLocale.cloud_inventory
  return (
    inventory.connect_local +
    ' ' +
    inventory.local_vault.replace('{vault}', label)
  )
}

async function keepRemoteSecret(page: Page, label: string) {
  await disableVaultIdleLock(page)
  await expect(page.getByTestId('vault-panel')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await addSecret(page, label, 'Remote fixture secret ' + label)
  return openStoreId(page)
}

/** Both stores are created and filed under one keyring through the ordinary UI. */
async function keepTwoVaults(page: Page, target: LocalFileSyncE2eTarget) {
  await connectGoogleDriveGenesisDevice(
    page,
    target.pat,
    target.repoName,
    target.stub,
  )
  const first = await keepRemoteSecret(page, 'North')
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 1)
  await openKeyringsPage(page)
  await page.getByTestId('keyring-new-vault').click()
  const secondName = 'Reference library'
  await page.getByTestId('login-vault-name-input').fill(secondName)
  await page.getByTestId('login-create-additional-vault-btn').click()
  await expect
    .poll(
      async () => {
        const open = await openStoreId(page)
        const entries = await listLocalVaultEntries(page)
        return entries.find((entry) => entry.store_id === open)?.label
      },
      { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS },
    )
    .toBe(secondName)
  const second = await openStoreId(page)
  expect(second).not.toBe(first)
  await expect(page.getByTestId('login-new-vault-panel')).toBeHidden({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  await switchToVaultFromKeyrings(page, second)
  await expect(
    page.getByRole('heading', { name: secondName, exact: true }),
  ).toBeVisible()
  expect(await keepRemoteSecret(page, 'East')).toBe(second)
  await syncKeyringNow(page)
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 2)
  return { first, second }
}

/** All three store IDs and both keyring logs come from signed records. */
async function seedThreeVaults(page: Page, target: LocalFileSyncE2eTarget) {
  const { first, second } = await keepTwoVaults(page, target)
  await connectGoogleDriveGenesisDevice(
    page,
    target.pat,
    target.repoName,
    target.stub,
  )
  const third = await keepRemoteSecret(page, 'South')
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 3)
  expect(new Set([first, second, third]).size).toBe(3)
  return { first, second, third }
}

test('creates a fresh Drive vault and reaches the invite without redundant pulls', async ({
  page,
}) => {
  const target = createSyncTarget('', 'first-cloud', E2eSyncProviderId.File)
  await page.clock.install()
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await page.getByTestId('setup-start-cloud').click()
  const checkSetup = await watchDriveSetup(page)
  await page.getByTestId('provider-option-oauth-file').click()
  await expect(page.getByTestId('guided-inventory-empty')).toBeVisible()
  expect(target.stub.getSharedFolders()).toHaveLength(0)
  await createFirstCloudVault(page, 'Citadel')
  await checkSetup({ total: 74, folderLists: 10 })
  await expect(page.getByTestId('onboard-enrollment-result')).toHaveCount(0)
  expect(target.stub.getSharedFolders()).toHaveLength(1)
  expect(target.stub.getKeyringEventFileCount()).toBeGreaterThan(0)
  expect(target.stub.getEventFileCount()).toBeGreaterThan(0)
  expect(await listLocalVaultEntries(page)).toHaveLength(1)
})

test('backs up the first local vault from its checklist and reopens the same vault after reload', async ({
  page,
}) => {
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  const target = createSyncTarget('', 'local-checklist', E2eSyncProviderId.File)
  await page.clock.install()
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await page.getByTestId('setup-open-vault').click()
  const label = 'Local notebook'
  await nameFirstVault(page, label)

  const card = page.getByTestId('keyring-card')
  // The landing leads with the new vault; the checklist opens from its row.
  await expect(card.getByTestId('vault-panel-open')).toBeVisible(timeout)
  const toggle = card.getByTestId('keyring-protection-toggle')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await toggle.click()
  const checklist = card.getByTestId('keyring-protection')
  await expect(checklist).toBeVisible(timeout)
  const storeId = await openStoreId(page)
  const keyringId = await card.getAttribute('data-keyring-id')
  ok(keyringId, 'Expected the local keyring')
  await expect(card.getByTestId('keyring-vault-row')).toHaveAttribute(
    'data-store-id',
    storeId,
  )
  const writes = watchDriveWrites(page)
  await checklist.getByTestId('keyring-protection-action').click()
  await expect(page).toHaveURL(/\/setup\?step=cloud&from=keyring$/)
  const guide = page.getByTestId('setup-guide')
  const checkSetup = await watchDriveSetup(page)
  await guide.getByTestId('provider-option-oauth-file').click()
  await expect(guide.getByTestId('guided-inventory-empty')).toBeVisible(timeout)
  expect(writes).toEqual([])
  const backup = guide.getByTestId('guided-inventory-backup')
  await expect(backup).toHaveAccessibleName(localBackupName(label))
  await expect(backup).toBeEnabled()
  // Hold the local Drive fixture's sync response while checking the live
  // progress frame. Release it even if a layout assertion fails.
  const diagram = guide.getByTestId('setup-diagram')
  await checkDiagramTitle(diagram)
  const status = guide.getByTestId('guided-cloud-status')
  const drive = 'https://www.googleapis.com/**'
  const release = Promise.withResolvers<void>()
  const holdSync = async (route: Route) => {
    if (
      await guide
        .locator('[data-testid="guided-cloud-status"][data-phase="syncing"]')
        .count()
    )
      await release.promise
    await route.fallback()
  }
  await page.route(drive, holdSync)
  try {
    await backup.click()
    await expect(status).toHaveAttribute('data-phase', 'syncing', timeout)
    for (const width of [440, 640, 700, 767, 1280]) {
      await page.setViewportSize({ width, height: 844 })
      await checkDiagramTitle(diagram)
      await expect(
        guide
          .getByTestId('guided-cloud-provider')
          .getByRole('heading', { level: 2 }),
      ).toHaveText(enLocale.provider_picker.google_drive)
      await expect(status).toHaveText(
        enLocale.auth_storage.connect_progress_syncing_title,
      )
      await expect(guide.getByTestId('setup-local-status')).toHaveText(
        enLocale.first_run.guide.local_status,
      )
    }
  } finally {
    release.resolve()
    await page.unroute(drive, holdSync)
  }
  await expect(guide.getByTestId('add-device-skip')).toBeEnabled(timeout)
  // Naming the local vault adds a signed rename event to this first upload.
  await checkSetup({ total: 75, folderLists: 8 })
  await checkDiagramTitle(diagram)
  expect(target.stub.getKeyringEventFileCount()).toBeGreaterThan(0)
  expect(target.stub.getEventFileCount()).toBeGreaterThan(0)
  await guide.getByTestId('add-device-skip').click()
  // Skipping the device invite leads to the keyrings; the vault opens there.
  await expect(page.getByTestId('keyrings-workspace')).toBeVisible(timeout)
  await expect(page).toHaveURL(/\/identities$/)
  await openVaultPage(page)
  await expect(page.getByTestId('vault-panel')).toBeVisible(timeout)
  expect(await openStoreId(page)).toBe(storeId)

  const item = { label: 'Synced item', value: 'synthetic-checklist-value' }
  await addSecret(page, item.label, item.value)
  await waitForSyncRemoteState(target, (state) => state.secretIds.length === 1)
  await page.reload()
  await reconnectSyncVault(page)
  expect(await openStoreId(page)).toBe(storeId)
  expect(await listLocalVaultEntries(page)).toEqual([
    { store_id: storeId, label },
  ])
  expect(await revealSecretValue(page, item.label)).toBe(item.value)
  await openKeyringsPage(page)
  await expect(card).toHaveAttribute('data-keyring-id', keyringId, timeout)
  await expect(card.getByTestId('keyring-protection-toggle')).toContainText(
    '1 of 3 done',
    timeout,
  )
  expect(target.stub.getSharedFolders()).toHaveLength(1)
})

test('inspects two cloud keyrings and their vaults before syncing the local vault or requesting access', async ({
  page,
  browser,
}) => {
  test.setTimeout(180_000)
  const target = createSyncTarget(
    '',
    'guided-cloud-choice',
    E2eSyncProviderId.File,
  )
  const stores = await seedThreeVaults(page, target)
  await page.goto('about:blank')

  const recipient = await createIsolatedContext(browser)
  try {
    const reader = await recipient.newPage()
    await target.stub.install(reader, { accessToken: target.pat })
    await reader.goto('/app/')
    await createLocalVaultOnLogin(reader, 'Local notebook')
    await disableVaultIdleLock(reader)
    const localId = await openStoreId(reader)
    const note = {
      label: 'Kept on this browser',
      value: 'Local fixture secret',
    }
    await saveApiKeyInVault(reader, note.label, note.value)

    const writes = watchDriveWrites(reader)

    // The directory lists actual keyring events, but their downloaded
    // contents cannot be verified. This is distinct from an empty Drive.
    const media =
      /^https:\/\/www\.googleapis\.com\/drive\/v3\/files\/e2e-file-event-[^?]+\?.*\balt=media\b/
    await reader.route(media, (route) => {
      const response: Parameters<typeof route.fulfill>[0] = {
        status: 200,
        contentType: 'application/x-yaml',
        body: 'malformed event',
      }
      return route.fulfill(response)
    })
    await openCloudSetupFromKeyring(reader)
    const guide = reader.getByTestId('setup-guide')
    await guide.getByTestId('provider-option-oauth-file').click()
    const inventory = guide.getByTestId('guided-cloud-inventory')
    const groups = inventory.getByTestId('setup-keyring')
    const failure = inventory.getByTestId('guided-inventory-error')
    const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
    await expect(failure).toBeVisible(timeout)
    await expect(failure).toHaveText(
      enLocale.provider_setup.google_event_unverified,
      timeout,
    )
    await expect(groups).toHaveCount(0)
    await expect(inventory.getByTestId('guided-inventory-empty')).toHaveCount(0)
    await expect(inventory.getByTestId('guided-inventory-backup')).toHaveCount(
      0,
    )
    expect(writes).toHaveLength(0)
    await reader.unroute(media)
    await inventory.getByTestId('guided-inventory-refresh').click()
    await expect(groups).toHaveCount(2, timeout)
    await expect(failure).toHaveCount(0)
    const cloudVault = (storeId: string) =>
      reader.locator(
        `[data-testid="inventory-vault"][data-store-id="${storeId}"]`,
      )
    const family = groups.filter({ has: cloudVault(stores.first) })
    const children = family.getByTestId('provider-keyring-vaults')
    await expect(children).toBeHidden()
    await family.getByTestId('inventory-keyring-toggle').press('Enter')
    const count = family.getByTestId('inventory-vault-count')
    await expect(count).toHaveText('Vaults 2')
    await expect(children).toBeVisible()
    await expect(children.getByRole('button')).toHaveCount(0)
    await expect(children.getByTestId('inventory-vault')).toHaveCount(2)
    await expect(
      children.locator(`[data-store-id="${stores.first}"]`),
    ).toBeVisible()
    await expect(
      children.locator(`[data-store-id="${stores.second}"]`),
    ).toBeVisible()
    await expect(
      children.locator(`[data-store-id="${stores.third}"]`),
    ).toHaveCount(0)
    const separate = groups.filter({ has: cloudVault(stores.third) })
    await expect(separate).toHaveAttribute('data-setup', 'requestToJoin')
    await separate.getByTestId('inventory-keyring-toggle').click()
    await expect(separate.getByTestId('setup-keyring-join')).toBeEnabled()
    await expect(separate.getByTestId('setup-keyring-continue')).toHaveCount(0)
    await expect(inventory.getByTestId('inventory-open-vault')).toHaveCount(0)
    const backup = inventory.getByTestId('guided-inventory-backup')
    await expect(backup).toBeEnabled()
    await expect(backup).toHaveAccessibleName(localBackupName('Local notebook'))
    expect(writes).toEqual([])
    expect(
      (await listLocalVaultEntries(reader)).map((entry) => entry.store_id),
    ).toEqual([localId])

    const joiningContext = await createIsolatedContext(browser)
    try {
      const joining = await joiningContext.newPage()
      await target.stub.install(joining, { accessToken: target.pat })
      await joining.goto('/app/')
      await createLocalVaultOnLogin(joining, 'Joining notebook')
      await disableVaultIdleLock(joining)
      const joiningLocal = await openStoreId(joining)
      await openCloudSetupFromKeyring(joining)
      await joining.getByTestId('provider-option-oauth-file').click()
      const chosenId = await separate.getAttribute('data-keyring-id')
      expect(chosenId).toBeTruthy()
      const chosen = joining
        .getByTestId('guided-cloud-inventory')
        .locator(`[data-keyring-id="${chosenId}"]`)
      await chosen.getByTestId('inventory-keyring-toggle').click()
      await chosen.getByTestId('setup-keyring-join').click()
      // The browser's existing key belongs to its local vault. Requesting
      // this other keyring uses the ordinary protected-key consent route.
      await expect(joining.getByTestId('new-keyring-key')).toBeVisible({
        timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
      })
      expect(
        (await listLocalVaultEntries(joining)).map((entry) => entry.store_id),
      ).toEqual([joiningLocal])
    } finally {
      await joiningContext.close()
    }

    // Checking this account can be abandoned without saving a provider or
    // affecting the offline vault.
    await guide.getByTestId('keyring-page-back').click()
    await guide.getByTestId('setup-back-to-ready').click()
    await openVaultPage(reader)
    expect(await openStoreId(reader)).toBe(localId)
    expect(await revealSecretValue(reader, note.label)).toBe(note.value)
    expect(writes).toEqual([])

    await openCloudSetupFromKeyring(reader)
    await guide.getByTestId('provider-option-oauth-file').click()
    await expect(groups).toHaveCount(2, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(writes).toEqual([])
    await backup.click()
    await expect(guide.getByTestId('drive-add-my-device')).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 4)
    expect(writes.length).toBeGreaterThan(0)
    expect(
      (await listLocalVaultEntries(reader)).map((entry) => entry.store_id),
    ).toEqual([localId])
  } finally {
    await recipient.close()
  }
})

test('keeps a failed account check separate from an empty cloud location and can retry it', async ({
  page,
}) => {
  const target = createSyncTarget(
    '',
    'guided-inventory-error',
    E2eSyncProviderId.File,
  )
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createLocalVaultOnLogin(page, 'Offline after a failed check')
  const localId = await openStoreId(page)
  const listing = /^https:\/\/www\.googleapis\.com\/drive\/v3\/files\?/
  await page.route(listing, (route) =>
    route.fulfill({
      status: 503,
      contentType: 'application/json',
      body: JSON.stringify({
        error: { code: 503, message: 'Temporary fixture outage' },
      }),
    }),
  )
  await openCloudSetupFromKeyring(page)
  const guide = page.getByTestId('setup-guide')
  await guide.getByTestId('provider-option-oauth-file').click()
  await expect(guide.getByTestId('guided-inventory-error')).toBeVisible()
  await expect(guide.getByTestId('guided-inventory-empty')).toHaveCount(0)
  await expect(guide.getByTestId('guided-inventory-backup')).toHaveCount(0)
  await page.unroute(listing)
  await guide.getByTestId('guided-inventory-refresh').click()
  await expect(guide.getByTestId('guided-inventory-empty')).toBeVisible()
  await expect(guide.getByTestId('guided-inventory-backup')).toBeEnabled()
  expect(target.stub.getSharedFolders()).toHaveLength(0)
  expect(
    (await listLocalVaultEntries(page)).map((entry) => entry.store_id),
  ).toEqual([localId])
})

test('the ordinary keyring workspace opens a granted store through its saved cloud after recovery', async ({
  page,
  browser,
}) => {
  test.setTimeout(180_000)
  const target = createSyncTarget(
    '',
    'granted-cloud-vault',
    E2eSyncProviderId.File,
  )
  const { first, second } = await keepTwoVaults(page, target)
  const words = await addRecoveryPassphrase(page)
  await syncKeyringNow(page)
  await page.goto('about:blank')

  const context = await createIsolatedContext(browser)
  try {
    const reader = await context.newPage()
    await target.stub.install(reader, { accessToken: target.pat })
    await reader.goto('/app/')
    await openLoginProviderSetup(reader)
    await reader.getByTestId('provider-option-oauth-file').click()
    await reader.getByTestId('google-sign-in-btn').click()
    await recoverListedKeyringWithWords(
      reader,
      { storeId: first, key: 'North', value: 'Remote fixture secret North' },
      words,
    )
    await disableVaultIdleLock(reader)
    expect(await openStoreId(reader)).toBe(first)
    const localIds = async () =>
      (await listLocalVaultEntries(reader)).map((entry) => entry.store_id)
    expect(await localIds()).toEqual([first])

    await openKeyringsPage(reader)
    await switchToVaultFromKeyrings(reader, second)
    expect(await openStoreId(reader)).toBe(second)
    expect(await revealSecretValue(reader, 'East')).toBe(
      'Remote fixture secret East',
    )
    expect((await localIds()).sort()).toEqual([first, second].sort())
  } finally {
    await context.close()
  }
})

// Both browsers recover the same existing Standard member with the default
// mock credential. A new High enrollment would instead require an invitation.
async function resumeStandardSetup(page: Page): Promise<void> {
  await page.goto('/app/')
  await seedStandardDevice(page)
  await disableLoginAutoUnlock(page)
  await page.goto('/setup')
  await (await expectSetupLocked(page)).click()
  await expectStorageChoice(page)
  // Only the setup unlock is manual. Restore normal E2E reload behavior
  // without clearing an actual lock set by the app.
  await page.evaluate(() => {
    const key = 'nook_vault_session_locked'
    if (sessionStorage.getItem(key) === '1') sessionStorage.removeItem(key)
  })
}

test('skips the device invite after creating or adopting a cloud keyring', async ({
  page,
  browser,
}) => {
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  const target = createSyncTarget('', 'optional-invite', E2eSyncProviderId.File)
  const skipInvite = async (device: Page, label: string) => {
    await expect(device.getByTestId('drive-invite-options')).toBeVisible(
      timeout,
    )
    await expect(device.getByTestId('onboard-device-submit')).toHaveCount(0)
    await expect(
      device.locator('[data-testid^="authorized-account-pick-"]:checked'),
    ).toHaveCount(0)
    await expect(device.getByTestId('onboard-enrollment-result')).toHaveCount(0)
    const skip = device.getByTestId('add-device-skip')
    await expect(skip).toHaveAccessibleName(label)
    const writes = watchDriveWrites(device)
    await skip.click()
    await expect(skip).toHaveCount(0, timeout)
    return writes
  }

  await target.stub.install(page, { accessToken: target.pat })
  await resumeStandardSetup(page)
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
  await expect(
    page.getByTestId('guided-inventory-backup'),
  ).toHaveAccessibleName(enLocale.cloud_inventory.set_up_keyring, timeout)
  await createFirstCloudVault(page, 'Citadel')
  const createdWrites = await skipInvite(
    page,
    enLocale.add_device.skip_to_keyrings,
  )
  await expect(page.getByTestId('keyrings-workspace')).toBeVisible(timeout)
  await expect(page).toHaveURL(/\/identities$/)
  const storeId = await openStoreId(page)
  expect(createdWrites).toEqual([])
  await page.reload()
  await expect(page.getByTestId('keyring-vault-row')).toHaveAttribute(
    'data-store-id',
    storeId,
    timeout,
  )
  await expect(page.getByTestId('setup-guide')).toHaveCount(0)

  const context = await createIsolatedContext(browser)
  try {
    const reader = await context.newPage()
    await target.stub.install(reader, { accessToken: target.pat })
    await page.goto('about:blank')
    await resumeStandardSetup(reader)
    await reader
      .getByTestId('setup-start-cloud')
      .click({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await reader.getByTestId('provider-option-oauth-file').click()
    const row = reader.getByTestId('setup-keyring')
    await expect(row).toHaveAttribute('data-setup', 'continue', timeout)
    const chosenId = await row.getAttribute('data-keyring-id')
    ok(chosenId, 'Expected a cloud keyring')
    await row.getByTestId('inventory-keyring-toggle').click()
    await row.getByTestId('setup-keyring-continue').click()
    const adoptedWrites = await skipInvite(
      reader,
      enLocale.add_device.skip_to_dashboard,
    )
    const card = reader.getByTestId('keyring-card')
    await expect(card).toHaveAttribute('data-keyring-id', chosenId, timeout)
    await expect(reader).toHaveURL(/\/identities$/)
    await expect(reader.getByTestId('vault-panel')).toHaveCount(0)
    expect(adoptedWrites).toEqual([])
    await expect(card.getByTestId('keyring-vault-row')).toHaveAttribute(
      'data-store-id',
      storeId,
      timeout,
    )
    await reader.reload()
    await expect(card).toHaveAttribute('data-keyring-id', chosenId, timeout)
    await expect(reader.getByTestId('setup-guide')).toHaveCount(0)
    await expect(card.getByTestId('keyring-vault-row')).toHaveAttribute(
      'data-store-id',
      storeId,
      timeout,
    )
  } finally {
    await context.close()
  }
})

test('discovers a signed keyring before creation and adopts it without a second local keyring', async ({
  page,
  browser,
}) => {
  test.setTimeout(150_000)
  const target = createSyncTarget(
    '',
    'guided-cloud-adoption',
    E2eSyncProviderId.File,
  )
  await target.stub.install(page, { accessToken: target.pat })
  await resumeStandardSetup(page)
  await keepVaultIdleLockDisabled(page)
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
  await expect(page.getByTestId('guided-inventory-empty')).toBeVisible()
  await page.getByTestId('guided-inventory-backup').click()
  const draft = page.getByTestId('login-vault-name-input')
  await expect(draft).toHaveValue('citadel')
  await draft.fill('Cloud library')
  await page.getByTestId('keyring-page-back').click()
  await page.getByTestId('guided-inventory-backup').click()
  await expect(draft).toHaveValue('Cloud library')
  expect(await listLocalVaultEntries(page)).toHaveLength(0)
  expect(target.stub.getSharedFolders()).toHaveLength(0)
  expect(target.stub.getKeyringEventFileCount()).toBe(0)
  expect(target.stub.getEventFileCount()).toBe(0)
  await page.getByTestId('guided-create-cloud-vault').click()
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await expect(page.getByTestId('drive-invite-options')).toBeVisible(timeout)
  const [original] = await listLocalVaultEntries(page)
  if (!original?.store_id) throw new Error('Missing cloud vault after creation')
  expect(original.label).toBe('Cloud library')

  const context = await createIsolatedContext(browser)
  try {
    const reader = await context.newPage()
    await target.stub.install(reader, { accessToken: target.pat })
    await page.goto('about:blank')
    await resumeStandardSetup(reader)
    const storage = reader.getByTestId('first-run-storage-step')
    await expect(storage).toBeVisible(timeout)
    const writes = watchDriveWrites(reader)
    const row = reader.getByTestId('setup-keyring')
    const use = row.getByTestId('setup-keyring-continue')
    const discover = async () => {
      await reader.getByTestId('setup-start-cloud').click()
      await reader.getByTestId('provider-option-oauth-file').click()
      await expect(row).toHaveCount(1, timeout)
      await row.getByTestId('inventory-keyring-toggle').click()
      await expect(use).toBeEnabled()
      await expect(use).toHaveAccessibleName(enLocale.cloud_inventory.open)
      await expect(row.getByTestId('setup-keyring-join')).toHaveCount(0)
      expect(await listLocalVaultEntries(reader)).toHaveLength(0)
      expect(writes).toEqual([])
    }
    await discover()
    const chosenId = await row.getAttribute('data-keyring-id')
    if (!chosenId) throw new Error('Missing cloud keyring ID')
    await reader.getByTestId('keyring-page-back').click()
    await reader.getByTestId('setup-back-to-ready').click()
    await expect(storage).toBeVisible()
    await disableLoginAutoUnlock(reader)
    await reader.reload()
    await (await expectSetupLocked(reader)).click()
    await expectStorageChoice(reader)
    await discover()
    await use.click()
    await expect(reader.getByTestId('drive-invite-options')).toBeVisible(
      timeout,
    )
    await expect(reader.getByTestId('vault-panel')).toHaveCount(0)
    await expect(reader.getByTestId('add-device-back')).toHaveCount(0)
    await reader.getByTestId('add-device-skip').click()
    await expect(reader.getByTestId('keyring-card')).toHaveAttribute(
      'data-keyring-id',
      chosenId,
      timeout,
    )
    const directory = await reader.evaluate(async () => {
      const manager = window.__nookVault?.admitManager()
      if (!manager || manager.isErr())
        throw new Error('Expected an unlocked device')
      const request = manager.value.keyring_directory_snapshot_request()
      try {
        const snapshot = await request.resolve()
        try {
          return {
            count: snapshot.length,
            selected: snapshot.selectedKeyringId,
          }
        } finally {
          snapshot.free()
        }
      } finally {
        request.free()
      }
    })
    expect(directory).toEqual({ count: 1, selected: chosenId })
    await reader.getByTestId('keyring-switcher').click()
    await expect(reader.getByTestId('keyring-recover')).toBeVisible()
    await expect(reader.getByTestId('keyring-switch-option')).toHaveCount(0)
    await reader.getByTestId('keyring-switcher').click()
    await switchToVaultFromKeyrings(reader, original.store_id)
    expect(await openStoreId(reader)).toBe(original.store_id)
    expect(
      (await listLocalVaultEntries(reader)).map((entry) => entry.store_id),
    ).toEqual([original.store_id])
  } finally {
    await context.close()
  }
})

async function approvePendingRequest(owner: Page): Promise<void> {
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await syncKeyringNow(owner)
  const pending = owner.getByTestId('keyring-join-request')
  await expect(pending).toHaveCount(1, timeout)
  const approve = pending.getByTestId('keyring-join-request-approve')
  await expect(approve).toBeEnabled(timeout)
  await approve.click()
  await expect(
    owner
      .getByTestId('app-success')
      .getByText(enLocale.identity_control.join_request_approved, {
        exact: true,
      }),
  ).toBeVisible(timeout)
  await expect(pending).toHaveCount(0, timeout)
}

test('keeps a pending join while creating a separate cloud keyring', async ({
  page,
  browser,
}) => {
  test.setTimeout(180_000)
  const target = createSyncTarget(
    '',
    'guided-request-access',
    E2eSyncProviderId.File,
  )
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await keepVaultIdleLockDisabled(page)
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
  await createFirstCloudVault(page, 'Shared vault')
  const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
  await expect(page.getByTestId('drive-invite-options')).toBeVisible(timeout)
  const [shared] = await listLocalVaultEntries(page)
  ok(shared?.store_id, 'Expected the original vault')
  await openKeyringsPage(page)
  const other = await createIsolatedContext(browser)
  try {
    const reader = await other.newPage()
    await target.stub.install(reader, { accessToken: target.pat })
    await reader.goto('/app/')
    await createFirstRunKey(reader)
    const writes = watchDriveWrites(reader)
    await reader.getByTestId('setup-start-cloud').click()
    await reader.getByTestId('provider-option-oauth-file').click()
    const row = reader.getByTestId('setup-keyring')
    await expect(row).toHaveAttribute('data-setup', 'requestToJoin', timeout)
    await row.getByTestId('inventory-keyring-toggle').click()
    await expect(row.getByTestId('setup-keyring-continue')).toHaveCount(0)
    expect(writes).toEqual([])
    await row.getByTestId('setup-keyring-join').click()
    await expect(row.getByTestId('setup-keyring-check')).toBeEnabled(timeout)
    expect(writes.length).toBeGreaterThan(0)
    expect(await listLocalVaultEntries(reader)).toHaveLength(0)
    const requestedId = await row.getAttribute('data-keyring-id')
    ok(requestedId, 'Expected the requested keyring')
    const inventory = reader.getByTestId('guided-cloud-inventory')
    const create = inventory.getByTestId('guided-inventory-backup')
    await expect(
      inventory
        .getByTestId('setup-keyring-list')
        .getByTestId('guided-inventory-backup'),
    ).toBeVisible()
    await expect(create).toBeEnabled(timeout)
    await reader.getByTestId('guided-inventory-refresh').click()
    await expect(row).toHaveCount(1, timeout)
    await expect(row.getByTestId('setup-keyring-join')).toHaveCount(0)
    await expect(row.getByTestId('setup-keyring-check')).toHaveCount(1, timeout)
    expect(await listLocalVaultEntries(reader)).toHaveLength(0)
    await expect(create).toBeEnabled(timeout)
    const beforeDraft = writes.length
    await create.click()
    await reader.getByTestId('login-vault-name-input').fill('Unsubmitted vault')
    await expect(
      reader.getByText(enLocale.workspace.separate_key_notice, { exact: true }),
    ).toBeVisible(timeout)
    await reader.getByTestId('keyring-page-back').click()
    await expect(row).toHaveAttribute('data-keyring-id', requestedId, timeout)
    await expect(row.getByTestId('setup-keyring-check')).toHaveCount(1, timeout)
    await expect(row.getByTestId('setup-keyring-join')).toHaveCount(0)
    expect(await listLocalVaultEntries(reader)).toHaveLength(0)
    expect(writes).toHaveLength(beforeDraft)

    await reader.evaluate(() =>
      localStorage.setItem('nook_e2e_passkey_mode', 'cancel'),
    )
    await createFirstCloudVault(reader, 'Independent vault')
    await expect(reader.getByTestId('guided-cloud-error')).toBeVisible(timeout)
    await reader.evaluate(() =>
      localStorage.removeItem('nook_e2e_passkey_mode'),
    )
    expect(await listLocalVaultEntries(reader)).toHaveLength(0)
    const foldersBeforeRetry = target.stub.getSharedFolders().length
    await reader.getByTestId('guided-cloud-retry').click()
    await expect(reader.getByTestId('login-vault-name-input')).toHaveValue(
      'Independent vault',
    )
    await reader.getByTestId('guided-create-cloud-vault').click()
    await expect(reader.getByTestId('drive-invite-options')).toBeVisible(
      timeout,
    )
    expect(target.stub.getSharedFolders()).toHaveLength(foldersBeforeRetry)
    const [independent] = await listLocalVaultEntries(reader)
    ok(independent?.store_id, 'Expected an independent vault')
    expect(independent.label).toBe('Independent vault')
    expect(independent.store_id).not.toBe(shared.store_id)
    await openKeyringsPage(reader)
    const card = reader.getByTestId('keyring-card')
    await expect(card).toBeVisible(timeout)
    const createdId = await card.getAttribute('data-keyring-id')
    ok(createdId, 'Expected an independent keyring')
    expect(createdId).not.toBe(requestedId)
    await reader.reload()
    await keepVaultIdleLockDisabled(reader)
    await expect(card).toHaveAttribute('data-keyring-id', createdId, timeout)

    // Collect the original request using the pending setup's own device key.
    const menu = reader.getByTestId('keyring-switcher')
    const options = reader.getByTestId('keyring-switch-option')
    await expect(menu).toBeEnabled(timeout)
    await menu.click()
    await expect(options).toHaveCount(2, timeout)
    await options.filter({ hasText: enLocale.workspace.pending_join }).click()
    const resume = reader.getByTestId('resume-keyring-setup')
    await expect(resume).toBeEnabled(timeout)
    await resume.click()
    await reader.getByTestId('provider-option-oauth-file').click()
    const pending = row.and(
      reader.locator(`[data-keyring-id="${requestedId}"]`),
    )
    await expect(pending).toBeVisible(timeout)
    await pending.getByTestId('inventory-keyring-toggle').click()
    await expect(pending.getByTestId('setup-keyring-join')).toHaveCount(0)
    const check = pending.getByTestId('setup-keyring-check')
    await expect(check).toBeEnabled(timeout)
    await approvePendingRequest(page)
    await check.click()
    await expect(reader.getByTestId('drive-invite-options')).toBeVisible(
      timeout,
    )
    await reader.getByTestId('add-device-skip').click()
    await expect(card).toHaveAttribute('data-keyring-id', requestedId, timeout)
    const vaults = card.getByTestId('keyring-vault-row')
    await expect(vaults).toHaveAttribute(
      'data-store-id',
      shared.store_id,
      timeout,
    )
    await switchToVaultFromKeyrings(reader, shared.store_id)
    expect(await openStoreId(reader)).toBe(shared.store_id)
    await openKeyringsPage(reader)
    await menu.click()
    await expect(options).toHaveCount(2, timeout)
    await options
      .and(reader.locator(`[data-keyring-id="${createdId}"]`))
      .click()
    await expect(card).toHaveAttribute('data-keyring-id', createdId, timeout)
    await expect(vaults).toHaveAttribute(
      'data-store-id',
      independent.store_id,
      timeout,
    )
    await switchToVaultFromKeyrings(reader, independent.store_id)
    expect(await openStoreId(reader)).toBe(independent.store_id)
  } finally {
    await other.close()
  }
})

async function interruptCloudCreation(page: Page, request: RegExp) {
  const target = createSyncTarget(
    '',
    'interrupted-discovery',
    E2eSyncProviderId.File,
  )
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await keepVaultIdleLockDisabled(page)
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
  let interrupted = 0
  await page.route(request, async (route) => {
    if (route.request().method() !== 'POST') return route.fallback()
    interrupted++
    await route.fulfill({
      status: 503,
      json: { error: { code: 503, message: 'Temporary Drive outage' } },
    })
  })
  await createFirstCloudVault(page, 'Local survivor')
  await expect(page.getByTestId('guided-cloud-error')).toBeVisible({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  expect(interrupted).toBeGreaterThan(0)
  await expect(page.getByTestId('drive-invite-options')).toHaveCount(0)
  return target.stub
}

test('a Drive folder failure preserves the name and creates nothing until retry', async ({
  page,
}) => {
  const folders = /^https:\/\/www\.googleapis\.com\/drive\/v3\/files/
  const drive = await interruptCloudCreation(page, folders)
  expect(await listLocalVaultEntries(page)).toHaveLength(0)
  expect(drive.getSharedFolders()).toHaveLength(0)
  await page.unroute(folders)
  await page.getByTestId('guided-cloud-retry').click()
  await expect(page.getByTestId('login-vault-name-input')).toHaveValue(
    'Local survivor',
  )
  await page.getByTestId('guided-create-cloud-vault').click()
  await expect(page.getByTestId('drive-add-my-device')).toBeEnabled({
    timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
  })
  expect(await listLocalVaultEntries(page)).toHaveLength(1)
  expect(drive.getSharedFolders()).toHaveLength(1)
})

test('finishes cloud setup while Drive has yet to report its new event files', async ({
  page,
}) => {
  const target = createSyncTarget('', 'delayed-changes', E2eSyncProviderId.File)
  await target.stub.install(page, { accessToken: target.pat })
  await page.goto('/app/')
  await createFirstRunKey(page)
  await keepVaultIdleLockDisabled(page)
  await page.getByTestId('setup-start-cloud').click()
  await page.getByTestId('provider-option-oauth-file').click()
  const releaseChanges = target.stub.holdDriveChanges()
  try {
    await createFirstCloudVault(page, 'Citadel')
    await expect(page.getByTestId('drive-add-my-device')).toBeEnabled({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(target.stub.getKeyringEventFileCount()).toBeGreaterThan(0)
    expect(target.stub.getEventFileCount()).toBeGreaterThan(0)
    expect(
      (await listLocalVaultEntries(page)).map((entry) => entry.label),
    ).toEqual(['Citadel'])
  } finally {
    releaseChanges()
  }
})

for (const resume of ['retry', 'reload']) {
  test(
    'keeps the committed vault through first upload failure and ' + resume,
    async ({ page }) => {
      const upload = /^https:\/\/www\.googleapis\.com\/upload\/drive\/v3\/files/
      const drive = await interruptCloudCreation(page, upload)
      const timeout = { timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS }
      const local = await listLocalVaultEntries(page)
      expect(local).toHaveLength(1)
      expect(local[0]?.label).toBe('Local survivor')
      expect(drive.getKeyringEventFileCount()).toBe(0)
      expect(drive.getEventFileCount()).toBe(0)
      if (resume === 'retry') {
        await page.unroute(upload)
        await page.getByTestId('guided-cloud-retry').click()
      } else {
        await disableLoginAutoUnlock(page)
        await page.reload()
        await (await expectSetupLocked(page)).click()
        const mount = page.getByTestId('provider-option-oauth-file')
        await expect(mount).toBeEnabled(timeout)
        await expect(page.getByTestId('drive-invite-options')).toHaveCount(0)
        await expect(
          page
            .getByRole('list', { name: 'Setup progress' })
            .locator('[aria-current="step"]'),
        ).toContainText('Cloud sync')
        await page.unroute(upload)
        await mount.click()
      }
      await expect(page.getByTestId('drive-add-my-device')).toBeEnabled(timeout)
      expect(drive.getKeyringEventFileCount()).toBeGreaterThan(0)
      expect(drive.getEventFileCount()).toBeGreaterThan(0)
      expect(drive.getSharedFolders()).toHaveLength(1)
      expect(
        (await listLocalVaultEntries(page)).map((e) => e.store_id),
      ).toEqual(local.map((e) => e.store_id))
    },
  )
}
