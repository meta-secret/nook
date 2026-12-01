import { test, expect, type Page } from './fixtures'
import {
  addSecret,
  addRecoveryPassphrase,
  openLoginProviderSetup,
  openStorageSettings,
  recoverListedKeyringWithWords,
  waitForVaultOperationsIdle,
  waitForVaultSyncIdle,
  unlockSetupWorkspace,
  connectGoogleDriveGenesisDevice,
  createIsolatedContext,
  createLocalVaultOnLogin,
  disableVaultIdleLock,
  ENROLLMENT_UNLOCK_TIMEOUT_MS,
  listLocalVaultEntries,
  openIdentitiesPage,
  openStoreId,
  openVaultPage,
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

async function keepRemoteSecret(page: Page, label: string) {
  await disableVaultIdleLock(page)
  await openVaultPage(page)
  await addSecret(page, label, 'Remote fixture secret ' + label)
  return openStoreId(page)
}

/** Both stores are created and filed under one identity through the ordinary UI. */
async function keepTwoVaults(page: Page, target: LocalFileSyncE2eTarget) {
  await connectGoogleDriveGenesisDevice(
    page,
    target.pat,
    target.repoName,
    target.stub,
  )
  const first = await keepRemoteSecret(page, 'North')
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 1)
  await openIdentitiesPage(page)
  await page.getByTestId('identity-new-vault').click()
  await page.getByTestId('login-vault-name-input').fill('Reference library')
  await page.getByTestId('login-create-additional-vault-btn').click()
  await expect.poll(() => openStoreId(page)).not.toBe(first)
  const second = await keepRemoteSecret(page, 'East')
  await syncKeyringNow(page)
  await waitForSyncRemoteState(target, (state) => state.secretIds.length >= 2)
  return { first, second }
}

/** All three store IDs and both identity logs come from signed records. */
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

test('inspects two cloud identities and their vaults before backing up the local vault or requesting access', async ({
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

    const writes: string[] = []
    reader.on('request', (request) => {
      const url = new URL(request.url())
      if (
        url.hostname === 'www.googleapis.com' &&
        ['POST', 'PUT', 'PATCH', 'DELETE'].includes(request.method())
      ) {
        writes.push(request.method() + ' ' + url.pathname)
      }
    })

    await reader.getByTestId('vault-start-cloud').click()
    const guide = reader.getByTestId('setup-guide')
    await guide.getByTestId('provider-option-oauth-file').click()
    await guide.getByTestId('google-sign-in-btn').click()
    const inventory = guide.getByTestId('guided-cloud-inventory')
    const groups = inventory.getByTestId('setup-identity')
    await expect(groups).toHaveCount(2, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    const cloudVault = (storeId: string) =>
      reader.locator(
        `[data-testid="inventory-vault"][data-store-id="${storeId}"]`,
      )
    const family = groups.filter({ has: cloudVault(stores.first) })
    const children = family.getByTestId('provider-keyring-vaults')
    await expect(children).toBeHidden()
    await family.getByTestId('inventory-keyring-toggle').press('Enter')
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
    await expect(separate.getByTestId('setup-identity-join')).toBeEnabled()
    await expect(separate.getByTestId('setup-identity-continue')).toHaveCount(0)
    await expect(inventory.getByTestId('inventory-open-vault')).toHaveCount(0)
    const backup = inventory.getByTestId('guided-inventory-backup')
    await expect(backup).toBeEnabled()
    await expect(backup).toHaveAccessibleName(/Local notebook/)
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
      await joining.getByTestId('vault-start-cloud').click()
      await joining.getByTestId('provider-option-oauth-file').click()
      await joining.getByTestId('google-sign-in-btn').click()
      const chosenId = await separate.getAttribute('data-identity-id')
      expect(chosenId).toBeTruthy()
      const chosen = joining
        .getByTestId('guided-cloud-inventory')
        .locator(`[data-identity-id="${chosenId}"]`)
      await chosen.getByTestId('inventory-keyring-toggle').click()
      await chosen.getByTestId('setup-identity-join').click()
      // The browser's existing key belongs to its local vault. Requesting
      // this other identity uses the ordinary protected-key consent route.
      await expect(joining.getByTestId('new-identity-key')).toBeVisible({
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
    await guide.getByTestId('identity-page-back').click()
    await guide.getByTestId('setup-back-to-ready').click()
    await guide.getByTestId('setup-open-vault').click()
    expect(await openStoreId(reader)).toBe(localId)
    expect(await revealSecretValue(reader, note.label)).toBe(note.value)
    expect(writes).toEqual([])

    await reader.getByTestId('vault-start-cloud').click()
    await guide.getByTestId('provider-option-oauth-file').click()
    const signIn = guide.getByTestId('google-sign-in-btn')
    await expect(
      signIn.or(inventory).filter({ visible: true }).first(),
    ).toBeVisible()
    if (!(await inventory.isVisible())) await signIn.click()
    await expect(groups).toHaveCount(2, {
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(writes).toEqual([])
    await backup.click()
    await expect(guide.getByTestId('setup-prepare-invite')).toBeEnabled({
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

test('keeps a failed account check separate from an empty backup and can retry it', async ({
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
  await page.getByTestId('vault-start-cloud').click()
  const guide = page.getByTestId('setup-guide')
  await guide.getByTestId('provider-option-oauth-file').click()
  await guide.getByTestId('google-sign-in-btn').click()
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

test('opens exactly the signed remote vault selected from the inspected account', async ({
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

    // Disconnect this browser's saved mount so its one offline vault can
    // select the cloud afresh. The keyring's signed grant for the second store remains.
    await openStorageSettings(reader)
    const provider = reader.getByTestId('settings-provider-oauth-file')
    await expect(provider).toBeVisible()
    await waitForVaultSyncIdle(reader)
    await waitForVaultOperationsIdle(reader)
    reader.once('dialog', (dialog) => dialog.accept())
    const savedProvider = reader.getByRole('listitem').filter({ has: provider })
    await savedProvider.locator('[data-testid^="remove-provider-"]').click()
    await expect(provider).toHaveCount(0)
    await reader.goto('/setup?step=cloud')
    await unlockSetupWorkspace(reader)
    await reader.getByTestId('provider-option-oauth-file').click()
    const inventory = reader.getByTestId('guided-cloud-inventory')
    if (!(await inventory.isVisible()))
      await reader.getByTestId('google-sign-in-btn').click()
    const row = inventory.locator(
      `[data-testid="inventory-vault"][data-store-id="${second}"]`,
    )
    const keyring = inventory
      .getByTestId('setup-identity')
      .filter({ has: reader.locator(`[data-store-id="${second}"]`) })
    await expect(row).toBeHidden()
    await keyring.getByTestId('inventory-keyring-toggle').press('Enter')
    await expect(row).toBeVisible()
    await expect(row).toHaveAttribute('data-access', 'syncs')
    expect(await localIds()).toEqual([first])
    const open = row.getByTestId('inventory-open-vault')
    await expect(open).toBeEnabled({ timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS })
    await open.click()
    await expect(reader.getByTestId('vault-panel')).toBeVisible({
      timeout: ENROLLMENT_UNLOCK_TIMEOUT_MS,
    })
    expect(await openStoreId(reader)).toBe(second)
    expect(await revealSecretValue(reader, 'East')).toBe(
      'Remote fixture secret East',
    )
    expect((await localIds()).sort()).toEqual([first, second].sort())
  } finally {
    await context.close()
  }
})
